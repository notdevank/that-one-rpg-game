# 09d — Open-world explorer port (player, animation, locomotion, swim, camera)

Status: **implemented and verified**. Files (owned by this slice):

| file | contents |
|---|---|
| `godot/scripts/world_player.gd` | `class_name WorldPlayer extends Node2D`: state + ports of `anim.rs`, `locomotion.rs`, `swim.rs`, the `move_explorer` glue of `runtime.rs`, the cliff-fall arc and `sync_visuals`; inner classes `Animator`, `Locomotion`, `FallbackWalker`; 8-dir atlas sprite, wade crop, submerged tint, optional contact shadow; per-frame outputs + FX events. |
| `godot/scripts/world_camera.gd` | `class_name WorldCamera extends RefCounted`: port of `camera.rs` (`FollowState` + spring) and the `CameraRig` half of `runtime.rs` (zoom stops, wheel notches, zoom tween, cover zoom, snapped focus, follow target, `apply_to(world_root)`, world↔view mapping, `view_half_extents`). |
| `godot/tests/test_world_player.gd` | Headless SceneTree test, **580 checks** in this project (incl. **40 real-`WorldCore` checks** when the extension is loaded), **534** in a bare project without the extension/atlas; exit 0/1. |
| this document | mapping, constants, contract, conventions, gaps, integration notes. |

The fixed-scene player (`scripts/player.gd`, 20×28 procedural 4-facing sprite) is **not**
touched or reused: it belongs to the six fixed water scenes. `scripts/player_art.gd` is
used as-is (no edits) for the 8-dir pack atlas + contact shadows.

Run: `godot --headless --path godot --script res://tests/test_world_player.gd`
(uses the atlas from `res://assets/player/manifest.json` when present — the other agent
copied it there — else `res://tests/golden/player/manifest.json`; atlas-only checks are
skipped when neither exists). `godot --headless --path godot --import` was run once so the
new `class_name`s are registered in `.godot/global_script_class_cache.cfg`
(`WorldPlayer`, `WorldCamera`).

**Real WorldCore verified.** The rebuilt `WorldCore` GDExtension (`godot/bin/libgodot_core.so`,
doc `09-world-core-api.md`) now implements the contract in §2 exactly. Section [10] of the
test drives the real class (guarded by `ClassDB.class_exists("WorldCore")`): real cliff drop
through `WorldPlayer` (fall duration/arc/impact/landing), real deep-water posture + 11-row
crop + tint, real current drift direction, a registered tile collider blocking the explorer
via `solid_blocked`, and 150 frames of walking on real terrain with projection / snapping /
water bookkeeping / camera leash consistency. Results in §8. The scene wiring
`scripts/world.gd` + `scripts/world_visuals.gd` (world agent) already uses this API — see
§7 note.

---

## 1. Public API

### `WorldPlayer` (Node2D)

State (same fields/semantics as `Explorer`, `runtime.rs:171-193`):

| field | meaning |
|---|---|
| `pos: Vector2` | ground-plane feet, world px (x right, y DOWN) |
| `facing: int` | `DIR_DOWN=0, DIR_DOWN_LEFT=1, DIR_LEFT=2, DIR_UP_LEFT=3, DIR_UP=4, DIR_UP_RIGHT=5, DIR_RIGHT=6, DIR_DOWN_RIGHT=7` |
| `moving`, `jump_z`, `jump_vel`, `fall: Dictionary` | actual movement; visual hop offset/velocity; cliff fall `{from, landing, t, duration, arc_h}` (empty = none) |
| `anim: WorldPlayer.Animator`, `locomotion: WorldPlayer.Locomotion` | state machines (below) |
| `water_depth`, `posture`, `wading`, `swimming`, `running_gait` | water posture (0..4) and flags of the last frame |
| `last_events`, `last_fx_events` | last frame's Animator events and FX events |
| `water_core`, `auto_step`, `camera_snapped`, `show_contact_shadow` | bound core; poll physical keys in `_physics_process` (true by default, tests set false); whole-pixel camera focus used for sprite snapping; contact shadow opt-in (default false, like Bevy's world `sync_visuals`) |
| `body`, `submerged`, `shadow: Sprite2D` | child sprites. `position` of the node = **snapped projected feet** (screen-space); children are offsets from it |

Methods:

* `setup(core)` — bind core, create children, load atlas, sync visuals.
* `step(delta, input := {}, core = null) -> Dictionary` — one `move_explorer` frame; returns `frame_out()`. `delta` clamped to 0.033 s (`runtime.rs:2170`). `input` keys (all optional): `"left"/"right"/"up"/"down"` bool axes, `"dir"` Vector2 added to the axes, `"sprint"` bool (Shift), `"jump"` bool (**edge**: pressed this tick), `"locked"` bool (a prompt owns the keyboard → no steering/hopping/drift, momentum stopped; Bevy `typing`).
* `reset(start, facing_dir := DIR_DOWN)` — `Explorer::new(start)`-equivalent hard reset (pos, facing, hop, fall, water, animator, locomotion).
* `sync_visuals(camera_override = null)` — recompute snapped positions + child sprites; pass the new `WorldCamera.snapped` (or set `camera_snapped`) after the camera steps.
* `frame_out() -> Dictionary` — fresh copy of the per-frame output: `pos`, `ground_pose` (Vector3 x,y,lift), `screen_feet`, `ground_feet`, `clip`, `clip_name`, `frame`, `facing`, `facing_name`, `wade_rows`, `posture`, `posture_name`, `water_depth`, `wading`, `swimming`, `moving`, `airborne`, `cliff_falling`, `fall`, `jump_z`, `jump_vel`, `lift`, `speed`, `running_gait`, `shadow_level`, `tint` (Color, alpha 150/255), `theme`, `camera_snapped`.
* `ground_pose() -> Vector3` — `(x, y, lift)`; during a cliff fall interpolates `from → landing` with smoothstep + sine arc (`Explorer::ground_pose`, `runtime.rs:219-231`).
* `camera_target(core = null) -> Vector2` — `(gx, gy − z(gx,gy))` for the rendered pose; ignores cosmetic lift (mirror of `follow_camera`, `runtime.rs:2638-2646`).
* `clip()`, `clip_name()`, `frame_index()`, `frame_region_rect(clip, dir, frame)`, `atlas_ready()`.
* Signals: `fx_event(kind, data)` with `kind ∈ {takeoff, apex, skid, bump, footstep, land, water_step, water_stroke}` (Bevy `PlayerFxEvent` payloads: `x`, `y` projected ground row, `dir`, `theme` = biome int, `run`, `side` 0/1, `depth`, `impact`, `heavy`, `sprint`), and `anim_event(kind, data)` for raw Animator timing events (`footstep`, `skid`, `bump`, `takeoff`, `apex`, `landed`, `swim_stroke`).
* Static pure helpers (all directly tested): `posture_from_depth`, `is_in_water`, `is_wading_posture`, `is_swimming_posture`, `posture_name`, `speed_multiplier`, `hop_power`, `can_hop`, `hop_velocity`, `current_factor`, `current_push`, `wade_submerge_px`, `submerge_px`, `depth_water_tint`, `shadow_level`, `dir8_from_vec`, `dir8_is_back`, `dir8_name`, `fall_params`, `slope_factor_target`, `stride_distance`, `steer_candidates`, `atlas_region`, `clip_frame_count`, `normalize_outcome`.

Constant names match `swim.rs` / `runtime.rs`: `DRY..SWIM`, `WALK_SPEED=68`, `SPRINT_SPEED=104`, `JUMP_VEL=78`, `GRAVITY=250`, `TIER_PX=21`, `CLIP_*`, `DIR_*`, `COLOR_*`, `WATER_DRY_MAX=0.02`, `WADE_ANKLE_MAX=0.14`, `WADE_KNEE_MAX=0.25`, `SWIM_DEPTH=0.36`, `SWIM_SPEED_MULT=0.68`, `FLOAT_SUBMERGE_PX=11`, `SUBMERGED_ALPHA=150`, …

### `WorldCamera` (RefCounted — pure model, no nodes)

| member | meaning |
|---|---|
| `step_follow(delta, screen_target)` | follow + zoom tween + snap (call once per frame with `player.camera_target(core)`); `delta` clamped to 0.1 |
| `snap_to(screen_target)` | teleport hard cut (rest focus, zero history) |
| `apply_to(world_root, view_center := (240,135))` | `world_root.scale = (zoom, zoom)`, `world_root.position = view_center − snapped·zoom` |
| `zoom_by(notches)`, `reset_zoom()` | wheel (positive = closer, whole stops, fractional accumulator), middle mouse |
| `focus()`, `snapped`, `zoom`, `smoothed_zoom`, `cover_zoom`, `wheel_accum` | state (as `CameraRig`) |
| `zoom_scale()`, `projection_scale()`, `coverage_zoom()` | `1 / smoothed_zoom` (clamped), `1 / zoom`, overlay coverage zoom |
| `world_to_view(p, view_center)`, `view_to_world(p, view_center)` | screen-space ↔ 480×270 view mapping at the smoothed zoom |
| `view_half_extents(zoom, aspect)` (static) | half extents of the view rect (streaming), mirror of `runtime.rs:1203-1215` |
| `FollowState` (inner) | pure follow state: `new(target, zoom_scale)`, `snap`, `step`, `focus`, `anchor_velocity`, `focus_velocity`, constants `CAMERA_Y_BIAS … MAX_STEP_SECS` (camera.rs values) |
| `critically_damped(x, v, target, smooth_time, dt)` / `rest_focus(target, zoom_scale)` | static spring step `Vector2(new_x, new_v)` / rest focus |

---

## 2. WorldCore contract used (duck-typed, optional methods guarded with `has_method`)

| method | use | if absent |
|---|---|---|
| `height_at(x, y) -> float` | ground z for projection, walker, fall drop, hop probe, gradient | 0.0 (flat) |
| `water_depth_at(x, y) -> float` | normalized depth 0..1; **negative (e.g. -1) → dry**, values clamped to 0..1 | dry |
| `biome_at(x, y) -> int` | `theme` in FX payloads / `frame_out` | 0 |
| `is_cliff_at(x, y) -> bool` | FallbackWalker wall predicate | gradient magnitude > `WALK_SLOPE_MAX` (4.5) |
| `gradient_at(x, y) -> Vector2` | slope speed factor; walker descent | central differences (0.25 px, same as `HeightField::gradient_at`) |
| `move_explorer(x, y, dx, dy, opts) -> Dictionary` | one crate `advance_explorer(from, delta)` query. Called with `opts = {"allow_fall": true}`; returns `{"x", "y", "drop", ...}` where `drop` is `null` or `{"from": Vector2, "landing": Vector2}` (arrays also accepted). The **drop filter lives in WorldPlayer** (`allow_fall` in the direct step only), exactly like `runtime.rs` around `advance_explorer`. | pure-GDScript `FallbackWalker` (see §7) |
| `solid_blocked(x0, y0, x1, y1) -> bool` (optional extension) | prop-footprint veto: `true` when the move `(x0,y0) → (x1,y1)` must be refused (return `false` when the move starts inside a footprint — "moving out is allowed", mirror of runtime `solid_blocked`) | no prop blocking |
| `water_flow_at(x, y) -> Vector3(fx, fy, speed)` (optional extension) | local current for `swim::current_push`; also accepts `{"fx","fy","speed"}` or `[fx, fy, speed]` | no drift |

`screen_y_at(x, y)` from the brief is **not needed**: the projection `y − z` is computed
locally from `height_at` (`ground_pose` + `camera_target` + frame outputs), which works
with any core (and with the fallback).

One frame calls `move_explorer` 1× on a clean direct step (≥ 90 % of the requested step
covered), 14× on a clipped cardinal step (1 direct + 1 unrotated fan candidate + 4 rotated
candidates × 2 axis orders), and **always with `allow_fall = true`** — the crate semantics
(drops reported) are filtered by the port. Tests assert all of this against a scripted
`MoveCore`.

Without `move_explorer` the core is only queried through `height_at` / `is_cliff_at` /
`gradient_at` and the FallbackWalker resolves traversal itself (same tolerances and feet
box as `crates/terrain_smooth/src/movement.rs`).

The real `WorldCore` (built 18:20) matches this contract: `move_explorer(x, y, dx, dy,
opts)` defaults to one pure crate `advance_explorer` query on `SmoothTerrain` (drops always
reported, `opts {"allow_fall": true}` accepted, extra keys like `dropped`/`drop_px`/`z`/
`blocked` ignored by `normalize_outcome`, opt-in `"steer": true` left unused), and
`gradient_at`, `water_flow_at`, `solid_blocked` (collider registry fed by
`set_tile_colliders`) are present. `solid_blocked` stays `false` until the tile streamer
registers prop footprints (`world.gd` does not yet call `set_tile_colliders`).

---

## 3. Rule-by-rule mapping

Line numbers in `src/smooth_terrain/*` unless noted. "Test" = the corresponding check(s)
in `tests/test_world_player.gd`.

### 3.1 Animator — `anim.rs` → `WorldPlayer.Animator`

| rule | Bevy source | Godot | Test |
|---|---|---|---|
| 13 clips, order, frame counts | `player_art.rs:119-166` | `CLIP_*`, `CLIP_NAMES`, `ANIM_FRAMES`; `Animator.CLIP_*` | clip table (§3) |
| initial state, all timers 0, `next_blink_at=1.8`, `next_look_at=5.0`, `rng=0x9E3779B9` | `anim.rs:209-238` | `Animator.reset()` | reset test |
| dt clamp 0..0.05 | `anim.rs:293` | `Animator.DT_MAX` | (implicit) |
| cooldown decay (`turn_cooldown`, `bump_cooldown`) | `anim.rs:295-296` | `update` | skid/bump tests |
| `cliff_falling` owns the body, `JumpFall` flip-book 0.10 s, re-entry only on mode change | `anim.rs:302-316` | `update` (CLIFF) | cliff tests |
| `swimming` owns the body: `Swim` distance-synced (30 px/cycle), treading `SwimIdle` 0.26 s × 4; resets `swim_phase`, strokes alternate every half cycle (`TAU/PI` crossings) | `anim.rs:321-360` | `update` (SWIM_MODE) | swim tests |
| leaving swim → ground machine same frame | `anim.rs:361-368` | `update` | swim tests |
| `landed` wins; duration `heavy ? 0.20+0.10·impact : 0.12+0.10·impact`; impact clamped 0..1 | `anim.rs:370-388` | `update` (M_LAND) | landing tests |
| `jump_started` → Takeoff 0.10 s, `apex_emitted=false`, `takeoff=true` | `anim.rs:390-403` | `update` (TAKEOFF) | jump tests |
| Takeoff frames: frame 0 while remaining > 0.05 s else 1; → Air | `anim.rs:413-427` | `update` | jump tests |
| Air clip from `jump_vel`: > 24 Rise, ≥ −24 Apex (event once), else Fall 0.10 s flip-book | `anim.rs:472-486` | `_apply_air_clip` | jump tests |
| Land frames: 0 while `elapsed < 55 %` else 1; → Ground ground_update | `anim.rs:432-443` | `update` (M_LAND) | heavy recovery |
| Turn one-shot: 2 frames at 0.055 s, resumes Ground when done or input stops | `anim.rs:444-459` | `update` (M_TURN) | skid tests |
| ground: moving & moved > 1e-4 → stride advance; reversal (`dot < −0.45`, cooldown 0) → Turn + `skid` | `anim.rs:488-522` | `_ground_update` | skid tests |
| no movement: `last_move_age` memory 0.16 s; wall-push (`intended > 0.02`, `moved < 0.25·intended`) → Walk frame 0 + bump every 0.36 s | `anim.rs:524-547` | `_ground_update` | bump test |
| stride: 32 px walk / 44 px run cycle, phase wrap at TAU·1024, footfall per π crossing alternating L/R | `anim.rs:549-579` | `_advance_stride` | walk/run tests |
| frame from phase `floor(phase mod TAU / TAU · frames)` | `anim.rs:581-585` | `frame_from_phase` | swim order test |
| idle: on activation roll blink `1.8+r·1.6` and look `5.2+r·3.0`; blink 0.13 s re-arm `+2.6+r·2.8`; glance 2×0.32 s re-arm `+6.5+r·4.5`; back views (Up, UpLeft, UpRight) skip blink and glance; breathing 0.22 s × 4 | `anim.rs:591-637` | `_idle_update` | idle tests |
| xorshift32 PRNG (`x ^= x<<13; x ^= x>>17; x ^= x<<5; (x & 0xFFFFFF)/2^24`) | `anim.rs:281-288` | `_rand01` (32-bit masked) | idle tests (timing) |

All **18** `#[cfg(test)]` tests of `anim.rs` are ported one-to-one (same assertions and
tolerances), plus the clip table. At player level all clips except the short idle beats
are produced through `step()` in §4-§6 (Walk, Run, Turn, Idle, JumpTakeoff/Rise/Apex/
Fall, Land, Swim, SwimIdle), and IdleBlink/IdleLook via a 14 s idle run.

### 3.2 Locomotion — `locomotion.rs` → `WorldPlayer.Locomotion`

| rule | Bevy source | Godot | Test |
|---|---|---|---|
| constants `ACCEL 18, BRAKE 26, AIR_CONTROL 9, AIR_START 0.70, AIR_DRAG 0.6, SLOPE_RATE 7, UPHILL 0.26, DOWNHILL 0.08, SLOPE_MIN 0.68, SLOPE_MAX 1.12, RUN_ENTER 86, RUN_EXIT 80, STOP 0.5, DOWNHILL_STRIDE_WEIGHT 0.35, STEER_ANGLES [0.28,−0.28,0.56,−0.56], STEER_ANGLE_PENALTY 0.20, STEER_DIRECT_ACCEPT 0.90` | `locomotion.rs:36-74` | `Locomotion.*` | §2 |
| `integrate(dt, dir, speed, gradient, grounded)` — dt clamp 0.1; airborne heading rotation + `max(speed_now, 0.70·speed)` target + air drag; slope factor low-pass along heading; `desired = dir·speed·slope_factor`; `velocity += (desired−velocity)·(1−e^{−rate·dt})`; snap to 0 below 0.5 px/s when braking | `locomotion.rs:226-308` | `Locomotion.integrate` | accel/brake, reversal, slope, air tests |
| `confirm_walk(dt, delta)` → `velocity = delta/dt`, snap below 0.5 | `locomotion.rs:314-322` | `Locomotion.confirm_walk` | accel/brake + player tests |
| `update_gait(speed, sprint_intent)` hysteresis | `locomotion.rs:328-336` | `Locomotion.update_gait` | gait test + player tests |
| `stop()` clears velocity/slope/gait | `locomotion.rs:207-211` | `Locomotion.stop` | gait test + fall tests |
| `slope_factor_target`, `stride_distance`, `steer_candidates` | `locomotion.rs:91-169` | same static names | §2 |

All **7** `#[cfg(test)]` tests are ported. Player-level checks add: 68/104 px/s steady
speeds, diagonal normalisation, walk→run from rest starts in Walk, Shift-release
hysteresis (4 frames in the test), uphill 0.8 → ×0.792, downhill ×1.064, steep climb ×0.68
(`SLOPE_SPEED_MIN`) stays Walk even with Shift (70.7 < 80 < 86), wall push, wall slide.

### 3.3 Swim / water posture — `swim.rs` → static helpers on `WorldPlayer`

| rule | Bevy source | Godot | Test |
|---|---|---|---|
| postures Dry < Ankle ≤ 0.14 < Knee ≤ 0.25 < Waist ≤ 0.36 < Swim; `!(depth > 0.02)` → Dry (NaN/negative dry) | `swim.rs:22-67` | `posture_from_depth` | §1 (ported test) |
| speed multipliers: dry 1.0, ankle 0.86, knee 0.72, waist `0.66 − 0.11·t`, swim 0.68 | `swim.rs:108-119` | `speed_multiplier` | §1 |
| hop power: dry 1.0, ankle 0.85, knee 0.65, waist/swim 0.0; `hop_velocity(base, depth)` | `swim.rs:126-133, 198-200` | `hop_power`, `can_hop`, `hop_velocity` | §1, §5 |
| current factor: dry 0, swim 0.56, else `0.18 + 0.28·depth/0.36`; `current_push` (34 px/s max, normalize flow, gate `flow_speed > 0.05`, dt > 0, in-water only) | `swim.rs:145-151, 207-225` | `current_factor`, `current_push` | §1, §6 drift |
| wade rows: `round(t·10)` clamped 1..10 while wading, 0 dry/swim; `submerge_px`: 11 for Swim | `swim.rs:162-180` | `wade_submerge_px`, `submerge_px` | §1, §6, §8 |
| tint bands (0.16 / 0.34 / 0.54 / 0.74), colours `water.rs:318-326` | `swim.rs:230-242` | `depth_water_tint` → `Color` | §1, §8 |
| surface tint alpha 150 for the submerged slice | `runtime.rs:2839-2841` | `Color8(t.r8,t.g8,t.b8,150)` | §8 |

All **7** `#[cfg(test)]` tests of `swim.rs` are ported. `SWIM_DEPTH = MAX_WADE_DEPTH =
0.36` matches the shader's `char_swim = char_depth > 0.36`.

### 3.4 Explorer glue — `runtime.rs:2160-2629` → `WorldPlayer.step`

Order of operations is the Rust order:

1. **Active fall** (`2181-2223`): `locomotion.stop()`, `fall.t += dt`; if finished: `drop_px = max(0, z(from) − z(landing))`, `pos = landing`, `fall = {}`, `moving = false`, `landed = {impact: clamp(0.62 + drop_px/30, 0.62, 1.0), heavy: true}`, `cliff_landed = true`; else animate the fluttering fall clip and **return** (no steering, no water update).
2. Water at feet before moving (`2231-2240`): `start_depth`, `start_posture`, optional `start_flow`; `airborne_at_start = jump_z > 0 || jump_vel > 0 || cliff_landed`; `grounded_posture/depth` are Dry/0 when airborne. A hop keeps its **launch** posture and speed until touchdown.
3. Input (`2242-2266`): axes from keys (or `input.dir` added); skipped when `cliff_landed` or `locked` (Bevy `typing`).
4. Hop (`2268-2301`): Space edge + `jump_z <= 0` + `jump_vel <= 0` + no high wall/cliff nearby (`1981-1994`: 8 angles × radii 0.55·9 and 9 px, |Δz| > 10 refuses) + `can_hop(grounded_posture)` → `jump_vel = hop_velocity(78, grounded_depth)`, `jump_started`. Then gravity: `z += vel·dt; vel −= 250·dt`; landing at `z <= 0`: impact `clamp(0.38 + 0.18·|vel|/78, 0.38, 0.60)` unless a hop started this frame.
5. Facing (`2303-2306`): `Dir8::from_vec(dir_n)` if non-zero; `sprint_intent = sprint && dir_n != 0`.
6. Speed (`2310-2315`): 104 / 68, × posture multiplier when `grounded_posture` is in water; airborne hops keep land speed.
7. Current drift (`2317-2332`): only grounded, not locked, optional `water_flow_at`; `current_push(grounded_posture, grounded_depth, flow, speed, dt)`.
8. `locked` → `locomotion.stop()` (`2336-2338`).
9. Ground work (`2343-2434`): gradient only when grounded & input; `walk_step = integrate(dt, dir_n, speed, gradient, grounded)`; `intended = speed·dt` if input; `can_fall = jump_z <= 0 && jump_vel <= 0 && !jump_started`; Phase 1 `_advance_smooth(...)` → on drop `enter_fall` (`landed = null`, `started_fall`), else `pos = outcome.pos`, `confirm_walk(dt, actual)`; Phase 2 drift via a plain `_advance` (no steering fan) with the same drop/prop rules; then `ground_delta`, `z_after`, `moving = length > 0.001`, `moved = stride_distance(ground_delta, z_after − z_before)`. On `cliff_landed`: no movement.
10. Water at the new position (`2436-2459`): reuse the start sample if `pos` is bit-identical; `airborne = cliff_falling || hop terms || jump_started`; `swimming = posture is Swim && !airborne`; `wading = posture is wading && !airborne`; `water_depth = depth if posture in water else 0`; `posture` = end posture.
11. Landing in deep water: `landed = null` (`2461-2466`) — no dry squash.
12. Gait (`2468-2472`): `update_gait(locomotion.speed(), sprint_intent)`.
13. `move_dir` = ground_delta direction (fallback `dir_n`).
14. Animator input (`2482-2497`): `anim_moving = moving && landed == null && !cliff_falling`; `sprinting = running_gait && anim_moving && !swimming`; `moved` is the stretched stride distance; `landed`, `jump_started`, `jump_vel`, `facing`, `dir_n`.
15. FX/events (`2502-2628`): dry when neither start nor end posture is in water → `takeoff/apex/skid/bump/footstep/land`; otherwise `water_step` (on crossing into water or a landing) + `water_step` per footstep + `water_stroke` per swim stroke; dressed with `(x, ground_y = y − z)`, `move_dir`, `theme = biome_at`, `depth`, `sprint`, `side`. Emitted as `last_fx_events` + `fx_event`; raw animator events as `anim_event`.

`_advance_smooth` (`2067-2158`): direct x-then-y step; a drop is authoritative only when
`allow_fall` and not solid-blocked; a non-drop outcome covering ≥ 0.90 of the step returns
at once; otherwise alternate y-then-x (diagonal input only) and the `steer_candidates`
fan around `steer_dir` (intended input direction, else the momentum direction) are tried
at the same length in both axis orders; only drop-free, prop-clear candidates are scored
`moved·ref_dir / len − penalty`, best score wins with a 1e-4 hysteresis, no candidate →
no movement.

`high_wall_or_cliff_nearby`, `enter_fall` (`fall_params`: duration
`clamp(0.20 + tiers·0.055, 0.22, 0.52)`, `tiers = drop_px/21`; arc
`min(4 + 0.14·drop_px, 20)`), and `ground_pose` (smoothstep + `sin(π·t)·arc_h`) are
ported verbatim.

### 3.5 Visual sync — `runtime.rs:2728-2881` → `WorldPlayer._update_visuals`

| rule | Bevy source | Godot |
|---|---|---|
| rendered pose `ground_pose()`; `ground_screen_y = gy − gz`, `sprite_screen_y = ground_screen_y − lift` | `2772-2776` | `_compute_frame` |
| sprite snap relative to the whole-pixel camera: `sx = cam.x + round(gx − cam.x)`, `sy = cam.y + round(sprite_screen_y − cam.y)`, `shadow_y = cam.y + round(ground_screen_y − cam.y)` | `2780-2782` | `_compute_frame` (`camera_snapped`) |
| wade rows only when `(wading || swimming) && fall.is_none() && jump_z <= 0` | `2793-2800` | `_wade_rows` |
| main cell rect `(0,0,20,32−rows)` with BOTTOM_CENTER anchor at the feet row (sprite sinks by `rows`) | `2801-2821`, `1576` | body region + `body.position = (−10, −(32 − rows))` |
| submerged slice rect `(0, 32−rows, 20, rows)` at TOP_CENTER `(sx, sy + 1)`, tint = depth-band colour, alpha 150 | `2825-2852` | submerged region + offset `(−10, +1)` + `Color8(...,150)` |
| contact shadow `shadow(lift > 7.5 ? 2 : lift > 2.5 ? 1 : 0)`, then forced Hidden | `2854-2876` | `show_contact_shadow` opt-in, hidden by default; level from `lift` |
| props z-sort | `2878-2880` | not in this node: `position = snapped feet` is the Y-sort key (see §8) |
| atlas frame by clip / Dir8 / frame | `2784-2785`, `player_art.rs:302` | `player_art.frame_region` + `atlas_texture` |

### 3.6 Camera — `camera.rs` + `CameraRig`

All **9** `#[cfg(test)]` tests of `camera.rs` are ported one-to-one (spring frame-rate
independence, projected climb + bias band, 4/20 px deadband, 168 px cliff drop with leash
and rest band, look-ahead lead/ease/cap/decay, snap + 360 px teleport hard cut + zoom
bias, zoom-scale framing, screen-constant trailing at 1×/2×/0.5×, frame-rate independence
on a moving climb) plus the `CameraRig` behaviour:

| rule | Bevy source | Godot |
|---|---|---|
| target = explorer's rendered ground contact `(gx, gy − gz)`, cosmetic lift ignored | `runtime.rs:2631-2646` | `WorldPlayer.camera_target()` |
| bias 12, spring times 0.10/0.13 s, deadband 8, look-ahead 0.25 s/24 px and 0.18 s/12 px, leash 96/64, anchor velocity rate 7 with caps ±240/±420, focus velocity caps ±420/±640, teleport distance 360, step clamp 0.1 — all × `zoom_scale = 1/smoothed_zoom` | `camera.rs:36-83, 137-233` | `WorldCamera.FollowState` + `WorldCamera.critically_damped` |
| zoom stops [0.5, 1.0, 1.5, 2.0], default 1.0; whole notches with fractional accumulator; clamps at stops and drops the remainder at a limit; `reset_zoom` | `runtime.rs:96-102, 319-346` | `WorldCamera.zoom_by`, `reset_zoom` |
| zoom tween `k = 1 − e^{−14·dt}`, snap to target below 0.0005; `cover_zoom` follows zoom-out at once and shrinks only when settled | `runtime.rs:289-307` | `WorldCamera.step_follow` |
| `projection_scale = 1/smoothed_zoom`, `coverage_zoom()` | `runtime.rs:349-357` | same |
| whole-pixel snap `snapped = round(focus)` after the continuous focus moved; smoothing never reads it back | `runtime.rs:303-306` | `step_follow` |
| wheel: Bevy `MouseScrollUnit::{Line, Pixel}` (pixels / 60), middle mouse reset | `runtime.rs:1958-1976` | `_unhandled_input` snippet in §8; trackpad `InputEventPanGesture` can feed fractional notches |
| `view_half_extents` (view height 270, aspect fallback 16:9, min aspect 1.0, zoom clamped) | `runtime.rs:1203-1215` | `WorldCamera.view_half_extents` |

---

## 4. Camera / zoom convention for the main scene

**World nodes live in screen-space coordinates** — the same space Bevy bakes tiles in:
a ground point `(wx, wy)` with height `z` is drawn at `(wx, wy − z)`; tiles at
`(tx·256, ty·256)`; sprites at their projected feet. There is no separate "camera" node:
the camera is a transform on one **`world_root: Node2D`** that parents every world node
(baked tiles, props, water overlay, and the `WorldPlayer`).

```gdscript
# once
var world_root := Node2D.new()          # under a CanvasLayer (identity canvas transform)
world_camera = WorldCamera.new(player.camera_target(core))   # 1x, rest focus
player.camera_snapped = world_camera.snapped

# every frame (same loop that steps the explorer; keep step and follow at the same dt)
player.step(delta, input, core)                       # via auto_step or manual input
world_camera.step_follow(delta, player.camera_target(core))
world_camera.apply_to(world_root)                     # scale = zoom, position = centre - snapped*zoom
player.camera_snapped = world_camera.snapped
player.sync_visuals()
```

`apply_to` sets `world_root.scale = (zoom, zoom)` and
`world_root.position = VIEW_CENTER − snapped·zoom` (`VIEW_CENTER = (240,135)`), so any
world-screen point `p` lands on view pixel

```
view_px = VIEW_CENTER + (p − snapped) · zoom
```

which is exactly Bevy's projection (`Transform::from_xyz(snapped.x, −snapped.y, 0)` +
`OrthographicProjection { scale: 1/zoom, ScalingMode::FixedVertical { viewport_height: 270 } }`,
`runtime.rs:1541-1556, 2647-2653`) expressed as a Node2D transform. `world_to_view()` /
`view_to_world()` implement the same mapping for mouse coordinates (e.g. a click in the
480×270 view maps back to tile space with `view_to_world(event.position)` then
`floor(p / 256)`). The world root is not scaled while `zoom == 1`, so pixel snapping is
the same as with the fixed-scene layers.

**Why it stays crisp.** `snapped` is whole virtual pixels (`round(focus)`) on every
frame, and the smoothing never reads it back; at rest the world is only translated by
integers, and with nearest filtering (project default `textures/canvas_textures/
default_texture_filter=0`, plus `TEXTURE_FILTER_NEAREST` on the player sprites) texels
map 1:1. Zoom stops are discrete (a wheel notch lands on a stop, never between):

* **1.0×** — 1 world px = 1 virtual px = 2 window px at the default 960×540 window.
* **2.0×** — 1 world px = 2×2 virtual px = 4×4 window px. Crisp.
* **0.5×** — 1 world px = 0.5 virtual px = 1 window px at 960×540 (nearest-sampled
  downscale; some world pixels are dropped, exactly what Bevy's 0.5× does on a 960×540
  window; the 480×270 view shows a 960×540 world region).
* **1.5×** — the one stop that cannot be uniform inside a 480×270 render target: 1 world
  px = 1.5 virtual px, so nearest sampling produces alternating 1/2-virtual-px columns
  (2/4 window px at 960×540) instead of Bevy's uniform 3 window px (Bevy renders straight
  at the 960×540 window). Still hard-edged, no blur — only the texel rhythm is uneven.
  Uniform 1.5× would need the world rendered at ≥ 720×405 rather than 480×270.
  The **zoom tween** between stops resamples at a fractional scale for the few frames of
  the tween (same as Bevy's ortho-scale tween) and settles on a crisp stop.

**Zoom input** (mirror of `mouse_zoom`, `runtime.rs:1958-1976`):

```gdscript
func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventMouseButton:
		if event.button_index == MOUSE_BUTTON_WHEEL_UP and event.pressed:
			world_camera.zoom_by(1.0)
		elif event.button_index == MOUSE_BUTTON_WHEEL_DOWN and event.pressed:
			world_camera.zoom_by(-1.0)
		elif event.button_index == MOUSE_BUTTON_MIDDLE and event.pressed:
			world_camera.reset_zoom()
	elif event is InputEventPanGesture:               # trackpad: fractional notches
		world_camera.zoom_by(-event.delta.y)
```

**Streaming** reads `world_camera.snapped` (whole px) or `focus()`, and
`WorldCamera.view_half_extents(world_camera.smoothed_zoom, aspect)` for the half extents;
tile range = `floor((focus ± half ± margin) / 256)` as `runtime.rs:1194-1215`. Zoomed-out
views cover up to 960×540 world px (more tiles); `coverage_zoom()` gives the zoom the
water/relief overlays should cover (follows zoom-out at once, shrinks only after the
zoom-in tween settles, so overlay textures are not reallocated per frame).

**Teleports** (seed/biome switch, respawn): after moving the explorer call
`world_camera.snap_to(player.camera_target(core))`; an unannounced jump > 360 px in one
step also hard-cuts inside `step_follow`.

**Y-sorting** against props: the player node's `position` is its snapped projected feet
`(sprite_x, sprite_y)`; Bevy's depth is `(sprite_y − cam_y)` plus `PLAYER_Z_BIAS` = 0.5 px
in the player's favour. In Godot either set `z_index = 1` on the player, or add a +0.5 px
`position.y` epsilon if the parent uses `y_sort_enabled`. (The player's own sprites are
children of the node, so the whole subtree sorts by the node's y.)

---

## 5. Atlas requirement & sprite composition

* `player_art.gd` (untouched) is used via `preload`. `setup()` / first `step()` calls
  `load_manifest()` (search order `res://assets/player/player_manifest.json`,
  `res://assets/player/manifest.json`, `res://tests/golden/player/manifest.json`) and
  `atlas_texture(manifest)` (needs `atlas.png` beside the manifest). The atlas is
  120×3328 RGBA, cell 20×32, 13 clips × 8 dirs (row = clip·8 + dir, col = frame, unused
  cells transparent). Anchor is bottom-centre of the cell.
* Required files in `godot/assets/player/` for the shipped game: `manifest.json` (or
  `player_manifest.json`), `atlas.png`, and optionally `shadow_0.png`–`shadow_2.png`
  (contact shadows; procedural bytes are identical when missing). Currently present:
  another agent copied them (`atlas.png`, `manifest.json`, `shadow_*.png`); the tests
  also accept only `tests/golden/player/` (the reference dump).
* The node builds three `Sprite2D`s in `_ready()`/lazily: `Shadow` (centered, hidden by
  default), `Submerged` (top-left anchored, visible only while the wade crop is active),
  `Body` (top-left anchored, bottom-centre placed on the feet row). All use
  `TEXTURE_FILTER_NEAREST` and the atlas texture, updating `region_rect` per frame (no
  texture uploads per frame, no per-frame allocation beyond the small frame dictionary).
* Without a manifest/atlas the node still simulates and `frame_out()` reports the layout
  (`atlas_ready() == false`, sprites hidden). Tests skip the atlas-only checks then.
* Sprite regions are computed from the manifest via `player_art.frame_region()` when
  available, else from the static table (`WorldPlayer.atlas_region`, identical math);
  the tests verify all **312** clip/dir/frame cells and that both paths agree.

---

## 6. Simplified / deferred (and known deviations)

1. **FX layer**: no particles. `fx_event`/`last_fx_events` mirror Bevy's `PlayerFxEvent`
   payloads (takeoff, apex, skid, bump, footstep, land, water_step, water_stroke) and
   `anim_event` mirrors the Animator timing events. Pushing `WaterStepEvent` /
   `WaterStrokeEvent` into the world-water PDE (`WaterInteractionQueue`,
   `water_world.rs`) is not done — there is no world-water overlay in Godot yet; the
   payloads carry what those structs need (`x`, ground `y`, `dir`, `depth`, `run`, `side`,
   `sprint`). Water wake furrow/foam, ripples, dust colours by tile kind and footprints
   are particle/water work.
2. **Current drift** is implemented (`current_push` + Phase-2 application) but dormant
   until the core exposes `water_flow_at(x, y)`. Bevy's `water_at` returns flow per point;
   the hook is the bridge. Dry land and still water never drift (tested).
3. **Prop footprints**: Bevy checks `ChunkCache::solid_blocked` on direct, steered and
   landing candidates. This node calls the optional `solid_blocked(x0, y0, x1, y1)` hook
   at the same points; without it (or without the hook in the core) solid props do not
   block. The **FallbackWalker** has no prop awareness at all.
4. **FallbackWalker** (used only when the core has no `move_explorer`): port of
   `movement.rs` with `STEP_UP 4.0`, `STEP_DOWN 4.5`, `WALK_SLOPE_MAX 4.5`,
   `MAX_SUBSTEP_PX 2.0`, feet box 9×5 (half 4.5/2.5), axis-separated substeps, structural
   cliffs via `is_cliff_at`, interior probes every 0.5 px, drop landing via downhill
   descent (0.7 px steps until gradient ≤ 1), feet-box clearance, exit test, final ring
   scan. Approximations: the walk slope limit is always `WALK_SLOPE_MAX` (no per-sample
   ramp mask), missing `is_cliff_at` falls back to "gradient magnitude > 4.5" (crates'
   synthetic-field default is 1.15, the generated terrain uses its structural
   classifier), and landing pixels on pathological terrain may differ from the crate's
   `is_cliff_sample` classification. With the real `WorldCore.move_explorer` none of this
   runs (the fan/allow_fall/prop logic around it is the same either way).
5. **Contact shadow**: Bevy's world `sync_visuals` ends with `Visibility::Hidden` for
   `PlayerShadowSprite` (the circular oval is disabled; the directional cast shadow in
   the shadow overlay replaces it). The node matches that default; `show_contact_shadow =
   true` draws the golden 18×6 / 14×5 / 10×4 shadow from `player_art.shadow_textures()`
   at `(feet.x, ground_row + 1)`, hidden while swimming. The directional cast shadow /
   `PlayerOcclusionMaterial` / world shadow overlay are the shadow-overlay port's job.
6. **No occlusion material / white flash tint** on the sprites; only the water tint of
   the submerged slice is applied (via `modulate`).
7. **`screen_y_at` unused** (projection computed from `height_at`), see §2.
8. **Y-sort**: this node exposes the sort key (`position.y` = snapped projected feet) but
   does not y-sort itself; see §4.
9. **`fall_params` / `_enter_fall`** compute `drop_px` from `height_at(from) −
   height_at(landing)` exactly like `enter_fall`; heavy landing impact
   `clamp(0.62 + drop_px/30, 0.62, 1.0)`; a fall that lands in deep water clears the
   landing event and enters Swim on the touchdown frame (tested at hop level: no Land
   clip, no landing event).
10. **Input**: `jump` is an edge (live poller edge-detects Space like `player.gd`);
    `dir` lets analog sticks or scripted tests feed a continuous vector. The live poller
    uses physical keys (WASD/arrows, Shift, Space) — no InputMap actions required.
11. **`water_depth_at` clamp** to 0..1 and NaN safety; `height_at` NaN → 0.
12. **dt clamps**: player 0.033 (`runtime.rs:2170`), Animator 0.05 (`anim.rs:293`),
    Locomotion integrate 0.1, Camera 0.1, zoom tween 0.1.
13. **Memory**: one atlas `ImageTexture` (120×3328) and 3 shadow textures per
    `WorldPlayer`; only one explorer exists in the world. `_ensure_visuals()` is lazy so
    pure-logic tests allocating many players stay cheap.
14. **Floating point**: GDScript uses 64-bit floats, Rust `f32`; thresholds/sequence
    behaviour matched all ported tests, but a boundary case sitting exactly on a frame
    edge could differ by one frame's rounding (not observed in any ported expectation).

---

## 7. Integration notes for `main.gd` / the world scene (the world phase)

`main.gd` (fixed six-scene Beach slice) is **not** modified by this slice. When the
smooth-terrain world is wired in (terrain tiles + WorldCore by the terrain agent):

1. **Layers / tree**: create a world `CanvasLayer` (the smooth-terrain world replaces the
   fixed-scene water canvas; decide its layer against the night tint / post / HUD layers
   already in `main.gd`). Put a `world_root: Node2D` inside it; add tiles, props, the
   water overlay and the `WorldPlayer` under `world_root`. `world_root` must have an
   identity transform of its own — `WorldCamera.apply_to()` drives it. If props and the
   player should y-sort, give the parent `y_sort_enabled = true` and ensure each prop's
   `position.y` is its projected base row (the player already exposes its feet row as
   `position.y`; add `z_index = 1` for the 0.5 px player tie-break).
2. **Setup**: `player = WorldPlayer.new()`, `player.auto_step = false` if the main loop
   drives it (recommended: drive it in the same loop as the camera so both use the same
   `delta`), `player.setup(core)`, `world_camera = WorldCamera.new(player.camera_target(core))`,
   `player.camera_snapped = world_camera.snapped`.
3. **Per frame** (order matters, mirrors Bevy `Move → Camera → Sync`): tick the terrain
   core / world streaming, `player.step(delta, input, core)` (or `auto_step = true`),
   `world_camera.step_follow(delta, player.camera_target(core))`,
   `world_camera.apply_to(world_root)`, `player.camera_snapped = world_camera.snapped`,
   `player.sync_visuals()`. If driving manually, build `input` from
   `Input.is_key_pressed` (WASD/arrows, Shift) and a Space edge; pass `"locked": true`
   while a text prompt (seed entry etc.) owns the keyboard.
4. **Teleports** (seed/biome/respawn): `player.reset(new_pos)`,
   `world_camera.snap_to(player.camera_target(core))`, then stream tiles around the new
   `snapped`/`focus`.
5. **Zoom**: feed `zoom_by(±1)` from wheel events and `reset_zoom()` from middle mouse
   (§4). Tile streaming and the water/relief overlay coverage read
   `smoothed_zoom` / `coverage_zoom()` / `snapped` / `view_half_extents()`.
6. **HUD**: `frame_out()` has posture name, depth, clip, facing, zoom via
   `world_camera.zoom`, tile = `floor(pos / 256)` in projected space if wanted (Bevy HUD
   fields `runtime.rs:2917-2999` are outside this slice).
7. **Water overlay shader**: the fixed-scene `water_canvas.set_char()` layout is the
   fixed-scene one (`char_info=(x, y, in_water, facing 0..3)`); the world branch of the
   shader (`water_pixel.wesl`, `scene_mode == 6`) wants world uniforms (depth, Dir8
   facing and the swim cutoff `depth > 0.36`). `frame_out()` supplies `screen_feet`
   (projected feet, world-screen space), `facing` (0..7), `water_depth`, `posture`,
   `swimming`/`wading`, `wade_rows`, `tint`; the water overlay port should read those on
   the same frame. `WorldPlayer` itself does not touch `water_canvas`.
8. **Resets / seeds**: `player.reset(start)` reproduces `Explorer::new(pos)`; the world
   camera `snap_to` is the equivalent of `CameraRig::snap_to` (no spring/look-ahead
   carry-over).
9. **Fixed-scene code** (`scripts/player.gd`, `player_art.gd`, water canvas, sky, HUD)
   remains untouched; the two players never coexist in one scene: `player.gd` draws the
   procedural 20×28 fixed-scene explorer on the fixed-scene layers, `WorldPlayer` draws
   the 20×32 pack atlas in the world.
10. **Existing wiring (observed 18:25, world agent's files, not owned here)**:
    `scripts/world.gd` already drives `WorldPlayer` + `WorldCamera` in the documented
    order: `WorldPlayer.new()`, `world_root.add_child(player)`, `player.setup(core)`,
    `player.auto_step = true`, `player.visible = false` (drawn by
    `scripts/world_visuals.gd` from `frame_out()` + `frame_region_rect()`), `player.reset(spawn)`,
    `WorldCamera.new(player.camera_target(core))`, `snap_to`, `apply_to(world_root,
    VIEW_CENTER)`, `sync_visuals(rig.snapped)`, `rig.step_follow(dt, player.camera_target(core))`
    in `_process`, `rig.zoom_by(±1)`/`reset_zoom()`, and reads `player.swimming/wading/
    posture/water_depth`, `WorldPlayer.posture_name/is_in_water`. `WorldVisuals` reproduces
    the Body/Submerged crop from `frame_out()["screen_feet"|"wade_rows"|"clip"|"facing"|
    "frame"|"tint"]` and y-sorts the player with props by `screen_feet.y + 0.5` (submerged
    slice at −0.2). All calls match the API documented here; no change was needed in
    `world.gd`/`world_visuals.gd`. Note for whoever owns `world.gd` (from world-core): the
    tile streamer should call `core.set_tile_colliders(tx, ty, footprints)` so the
    `solid_blocked` hook activates, and `find_biome_sample(..., 24)` on the `B` key is too
    small (>= 1500 tiles recommended for the biome tour).

---

## 8. Tests — coverage and results

`godot --headless --path godot --script res://tests/test_world_player.gd`

* **This project (pack atlas + WorldCore extension): `WORLD PLAYER TEST: 580 passed, 0
  failed`, exit 0** (≈ 2.7 s; 540 core/fake checks + 40 real-`WorldCore` checks).
* **Bare `/tmp` project (scripts + test + `player_art.gd` only, no atlas, no extension):
  `534 passed, 0 failed`, exit 0** — atlas-only checks skipped, crop layout still checked,
  real-core section skipped with one explicit check.
* **Real WorldCore smoke (section [10]), seed 7**: spawn (-657.52, -769.29), z 4.154;
  `gradient_at` == central differences e=0.25; `move_explorer` shapes parsed by
  `normalize_outcome`; a real cliff drop found near (-843.5, -877.3) (from (-845.5,
  -877.3) → landing (-836.8, -867.1), drop 51.06 px) triggered through `WorldPlayer` in 3
  frames: duration 0.334 s == `fall_params(51.06)`, arc 11.15 px, heavy landing impact
  1.000 at the core's landing; real deep water at (12.5, -1239.3) depth 0.50 → Swim
  posture, 11-row crop, SwimIdle, tint = band colour at alpha 150; real flowing water
  (speed 0.39, depth 0.12) → drift 0.49 px in 8 frames along the flow (dot 1.00), no
  locomotion velocity accumulation; a registered tile collider `[[x+45, y, 20, 30]]`
  blocks the explorer at dx 20.4 px (vs 64.8 px free), the stopped explorer is pressed
  against the footprint, moving away is allowed, `clear_colliders()` empties the registry;
  150 frames walking/sprinting on real terrain: finite, projection = `cam + round((y −
  height_at) − cam)` every grounded frame, camera snapped applied, `water_depth/posture`
  track `core.water_depth_at` each grounded frame, vertical camera leash holds.
* `test_player.gd` still passes (269 passed) — fixed-scene player unaffected;
  `godot --headless --path godot --quit-after 12` boots the main scene with no script
  errors; `--import` registers `WorldPlayer`/`WorldCamera` class names.
* Test sections (all in `tests/test_world_player.gd`):
  1. swim rules — all 7 `swim.rs` Rust tests + fall parameters + shadow levels + Dir8;
  2. locomotion — all 7 `locomotion.rs` Rust tests;
  3. Animator — all 18 `anim.rs` Rust tests + clip table (all 13 clips);
  4. player ground movement — accel/brake, 68/104 steady speeds, gait hysteresis,
     diagonal, slope (0.8 uphill/downhill, 1.5 steep climb), wall block/slide, braced
     Walk 0 + bump cadence, skid/Turn, 14 s idle beats;
  5. hop — 78 launch, apex, airtime, split clips, landing impact/heavy, mid-air Space
     ignored, wall/cliff probe refusal, ankle/knee damped hops, waist/deep refusal,
     momentum carry while sprinting, hop-off-ledge protection, cliff fall from/landing,
     duration/arc/impact, mid-fall ground_pose interpolation, steering ignored, heavy
     Land squash, walk away after landing;
  6. water — Dry→Knee→Waist→Swim bands, exact speed tiers (×0.72, ×0.56, ×0.68, ×1.8
     with Shift = 70.72), crop rows 6/10/11, hop rules per depth, hop from knee water
     across into deep water (airborne posture Swim + swimming false → touchdown Swim with
     no Land clip/landing event), -1 depth dry, minimal core, optional current drift
     (gross = 34·0.8·(0.18+0.28·0.2/0.36), dry/locked/airborne no drift);
  7. WorldCore contract — call counts (1 on clean step, 14 on clipped cardinal step),
     `opts.allow_fall`, drop acceptance/rejection, FallState from core drop, drop payload
     shapes, `solid_blocked` hook enter/exit;
  8. atlas/visuals — 312 atlas cells, manifest agreement, camera-relative snapping
     (whole pixels, negative rounding), height projection, wade crop (20×22 + 20×10 slice
     at +1 row), tint MID/DEEP at alpha 150, SwimIdle/deep crop, airborne full cell,
     hop lift vs shadow row, shadow levels 18×6/14×5/10×4, hidden by default/while
     swimming;
  9. camera — all 9 `camera.rs` Rust tests, rig zoom stops/notch accumulator/tween/
     settle/cover zoom/reset, snapped rounding, view_half_extents, apply_to +
     world↔view mapping at 1×/2×/0.5×, player→camera integration (rest bias 12, walking
     lead/leash, hop lift ignored, snap_to, cliff drop through the camera within leash,
     rest band after landing);
  10. **real WorldCore** (skipped cleanly when the class is absent): hooks present,
     `gradient_at` formula, `move_explorer` shapes through `normalize_outcome`, a real
     cliff drop driven through `WorldPlayer` (duration/arc/impact/landing), real deep
     water posture/crop/tint/SwimIdle, real current drift (direction + no velocity
     accumulation), registered tile collider blocking via `solid_blocked` (enter refused,
     pressed at the ellipse, leaving allowed, clear), and 150 frames walking/sprinting on
     real terrain with projection/snap/water/camera consistency.

The test creates its `WorldPlayer`s through a helper that frees them at the end (no
leaked nodes/textures in the output).

**Rendered verification (windowed, real world scene).** `godot --path godot -- --seed 42
--capture /tmp/world_cap42.png --warmup 6` renders the 20×32 pack explorer standing in the
open (8-dir sprite, facing down) among terrain/props/HUD; seed 7's spawn happens to sit
behind a tree canopy (the prop's sort key is larger — correct Y-sort, the explorer is
occluded exactly like Bevy's `(y + z)` depth). A `/tmp` helper booted `world.gd`, reset the
explorer onto water points found with `WorldCore.water_depth_at` and captured:
deep water (`depth 0.551`) → `posture 4, swimming, clip SwimIdle, wade_rows 11` with the
head/torso above the surface and the blue-tinted submerged slice below; waist water
(`depth 0.270`) → `posture 3, wading, clip Idle, wade_rows 8` with the tinted submerged
slice. This confirms the `WorldPlayer` → `WorldVisuals` (`frame_out()` crop + `tint`) →
`WorldCamera` path end-to-end on the real WorldCore terrain.

---

## 9. Open issues / follow-ups

1. **WorldCore** is built and the contract is verified against it (§8 real-core smoke:
   cliff drop, deep water, current drift, collider blocking, 150-frame walk). The
   FallbackWalker remains for cores without `move_explorer`. The collider registry only
   becomes active once the tile streamer registers prop footprints (`world.gd` does not
   call `set_tile_colliders` yet — world-core's note).
2. **World water/wake/splash integration** and **particle FX** are deferred (events are
   emitted, nothing consumes them yet).
3. **Live visual checks** are done for the explorer: dry sprite on real terrain (seed 42
   capture), deep-water float crop/tint, waist-water wade crop/tint (windowed captures via
   `world.gd` + a `/tmp` teleport helper, §8). The seed-7 spawn is hidden behind a tree
   canopy by design (Y-sort). Full-scene visuals (relief/water overlay/weather/night) are
   the world renderer's scope and were not evaluated here.
4. **1.5× zoom** is uneven inside the 480×270 viewport (documented in §4); if uniform
   1.5× pixels become a requirement, render the world into a SubViewport sized
   `round(480·zoom) × round(270·zoom)` or restrict the stops to 0.5/1/2.
5. **Y-sort tie-break** and the directional cast shadow need the prop/shadow overlay
   layer from the world renderer; the data (`screen_feet`, `position.y`, `shadow_level`)
   is exposed.
6. **`main.gd` wiring** is intentionally not done here (fixed-scene slice untouched).
