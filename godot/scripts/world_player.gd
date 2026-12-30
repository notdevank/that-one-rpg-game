class_name WorldPlayer
extends Node2D
## Open-world explorer for the smooth-terrain world (Bevy 0.20 -> Godot 4.8).
##
## Direct port of the Bevy smooth-terrain explorer logic, rule-for-rule:
##   src/smooth_terrain/anim.rs        -> Animator        (PlayerAnimator state machine)
##   src/smooth_terrain/locomotion.rs  -> Locomotion      (LocomotionState + pure helpers)
##   src/smooth_terrain/swim.rs        -> static helpers  (WaterPosture rules)
##   src/smooth_terrain/runtime.rs     -> step()          (Explorer + move_explorer +
##                                                          advance_explorer_smooth +
##                                                          enter_fall + sync_visuals)
##   crates/terrain_smooth/src/movement.rs -> FallbackWalker (approximation used only when
##                                                          the core has no move_explorer())
## Mapping + rationale: godot/docs/research/09d-world-player.md.
##
## COORDINATES. `pos` is the GROUND-PLANE feet point in world pixels (x right, y DOWN).
## Rendering uses the 3/4 height projection `screen = (x, y - z - lift)` (Bevy
## `Explorer::ground_pose()` + `height_at`): climbing lifts the explorer up-screen.
## This node's children live in SCREEN-SPACE coordinates (the same space as the baked
## tiles) and are positioned every step; put the node under the world root that
## `WorldCamera.apply_to()` transforms. `camera_snapped` holds the camera's whole-pixel
## focus so sprites snap relative to the camera exactly like Bevy's `sync_visuals`:
##   sprite_x       = cam.x + round(gx - cam.x)
##   sprite_y       = cam.y + round((gy - gz - lift) - cam.y)
##   shadow_y       = cam.y + round((gy - gz) - cam.y)
##
## VISUALS. The node's own `position` is the snapped projected feet (screen-space). Three
## child Sprite2Ds (created lazily, positioned relative to the node): `Body` (20x32 atlas
## cell, bottom-centre on the projected feet, cropped to the upper 32 - wade_rows rows
## while wading/swimming),
## `Submerged` (the hidden bottom `wade_rows` rows drawn below the feet row, tinted with
## the depth-band water colour at alpha 150, 1 px below the body), `Shadow` (18x6 / 14x5 /
## 10x4 contact shadow, HIDDEN by default exactly like Bevy's world `sync_visuals`; set
## `show_contact_shadow = true` to draw it). The frame art comes from `player_art.gd`'s
## 8-dir pack atlas (`load_manifest` / `atlas_texture` / `frame_region`); without a
## manifest/atlas the node still simulates and returns `frame_out()`, sprites stay hidden.
##
## `step(delta, input, core)` = one frame of `move_explorer` (`runtime.rs:2160-2629`).
## `input` keys (all optional, bool unless noted):
##   "left"/"right"/"up"/"down": axis intent   "dir": Vector2 added to the axis
##   "sprint": Shift held                       "jump": Space *pressed this tick* (edge)
##   "locked": true while a text prompt owns the keyboard (Bevy `typing`): no steering,
##             hopping, current drift; locomotion momentum is stopped at once.
## `core` is duck-typed (see 09d §2). Required: `height_at(x, y) -> float`. Optional:
##   `water_depth_at(x, y) -> float`   normalized 0..1; negative / missing -> dry
##   `biome_at(x, y) -> int`, `is_cliff_at(x, y) -> bool`, `gradient_at(x, y) -> Vector2`
##   `move_explorer(x, y, dx, dy, opts) -> Dictionary`  crate `advance_explorer` semantics
##       -> {"x", "y", "drop": null | {"from": Vector2, "landing": Vector2}, ...}; called
##       with {"allow_fall": true} (the drop filter lives in this port, like runtime.rs)
##   `solid_blocked(x0, y0, x1, y1) -> bool`  optional prop-footprint veto (Bevy ChunkCache)
##   `water_flow_at(x, y) -> Vector3(fx, fy, speed)`  optional river current (dormant unless
##       the core exposes it; swim::current_push rules are implemented + tested)
## Without `move_explorer` a pure-GDScript approximate walker (FallbackWalker) runs.
##
## Per-frame outputs for the renderer: `frame_out()` (sprite clip/frame/facing, snapped
## screen positions, wade rows, posture/water_depth, jump_z/fall, shadow level, tint),
## `ground_pose()`, `camera_target(core)`, and the event fields/signals `last_events`
## (Animator events), `last_fx_events` + `fx_event(kind, data)` (Bevy PlayerFxEvent-like:
## takeoff/apex/skid/bump/footstep/land/water_step/water_stroke) and `anim_event`.

# ======================================================================================
# Constants (runtime.rs:87-136, anim.rs:24-54, locomotion.rs:34-74, swim.rs:21-38)
# ======================================================================================
const VIEW_W: int = 480
const VIEW_H: int = 270
const CELL_W: int = 20
const CELL_H: int = 32

## runtime.rs:105-109.
const WALK_SPEED: float = 68.0
const SPRINT_SPEED: float = 104.0
const JUMP_VEL: float = 78.0
const GRAVITY: float = 250.0
## runtime.rs:2170 — move_explorer clamps dt to 0.033 s.
const DT_CLAMP: float = 0.033
## runtime.rs:126-127 — Space hop refused next to a cliff face / high wall.
const HOP_CLIFF_PROBE_PX: float = 9.0
const HOP_CLIFF_CLEARANCE_PX: float = 10.0
## terrain_smooth::TIER_PX (crates/terrain_smooth/src/field.rs:74), used by enter_fall.
const TIER_PX: float = 21.0
## runtime.rs:1998-2017 — cliff-fall animation parameters.
const FALL_DURATION_BASE: float = 0.20
const FALL_DURATION_PER_TIER: float = 0.055
const FALL_DURATION_MIN: float = 0.22
const FALL_DURATION_MAX: float = 0.52
const FALL_ARC_BASE: float = 4.0
const FALL_ARC_PER_PX: float = 0.14
const FALL_ARC_MAX: float = 20.0
## runtime.rs:2199, 2294 — landing impact tiers.
const HEAVY_IMPACT_BASE: float = 0.62
const HEAVY_IMPACT_PER_PX: float = 1.0 / 30.0
const HEAVY_IMPACT_MAX: float = 1.0
const HOP_IMPACT_BASE: float = 0.38
const HOP_IMPACT_SCALE: float = 0.18
const HOP_IMPACT_MIN: float = 0.38
const HOP_IMPACT_MAX: float = 0.60

# --- WaterPosture (swim.rs:22-38) ---------------------------------------------------------
const DRY: int = 0
const ANKLE: int = 1
const KNEE: int = 2
const WAIST: int = 3
const SWIM: int = 4
const WATER_DRY_MAX: float = 0.02
const WADE_ANKLE_MAX: float = 0.14
const WADE_KNEE_MAX: float = 0.25
const SWIM_DEPTH: float = 0.36
const SWIM_SPEED_MULT: float = 0.68
const MAX_WADE_SUBMERGE_PX: float = 10.0
const FLOAT_SUBMERGE_PX: int = 11
const RIVER_FLOW_MAX_PX_PER_SEC: float = 34.0
const POSTURE_NAMES: Array = ["dry", "ankle-deep", "knee-deep", "waist-deep", "swimming"]
## Depth-band water colours (src/water.rs:318-326); same bands as the fixed player.
const COLOR_SHOAL := Color8(148, 240, 220, 255)
const COLOR_SHALLOW := Color8(60, 194, 200, 255)
const COLOR_MID := Color8(27, 138, 184, 255)
const COLOR_DEEP := Color8(20, 80, 144, 255)
const COLOR_ABYSS := Color8(11, 36, 84, 255)
## Submerged-silhouette alpha (runtime.rs:2840: Color::srgba_u8(r, g, b, 150)).
const SUBMERGED_ALPHA: int = 150

# --- Clips (PlayerAnim::ALL, src/player_art.rs:119-133) ------------------------------------
const CLIP_IDLE: int = 0
const CLIP_IDLE_BLINK: int = 1
const CLIP_IDLE_LOOK: int = 2
const CLIP_WALK: int = 3
const CLIP_RUN: int = 4
const CLIP_TURN: int = 5
const CLIP_JUMP_TAKEOFF: int = 6
const CLIP_JUMP_RISE: int = 7
const CLIP_JUMP_APEX: int = 8
const CLIP_JUMP_FALL: int = 9
const CLIP_LAND: int = 10
const CLIP_SWIM_IDLE: int = 11
const CLIP_SWIM: int = 12
const CLIP_COUNT: int = 13
const CLIP_NAMES: Array = [
	"Idle", "IdleBlink", "IdleLook", "Walk", "Run", "Turn", "JumpTakeoff", "JumpRise",
	"JumpApex", "JumpFall", "Land", "SwimIdle", "Swim",
]
const ANIM_FRAMES: Array = [4, 1, 2, 6, 6, 2, 2, 1, 1, 2, 2, 4, 6]

# --- Dir8 (src/player_art.rs:216-292), clockwise from Down (y down) ------------------------
const DIR_DOWN: int = 0
const DIR_DOWN_LEFT: int = 1
const DIR_LEFT: int = 2
const DIR_UP_LEFT: int = 3
const DIR_UP: int = 4
const DIR_UP_RIGHT: int = 5
const DIR_RIGHT: int = 6
const DIR_DOWN_RIGHT: int = 7
const DIR_NAMES: Array = [
	"down", "down_left", "left", "up_left", "up", "up_right", "right", "down_right",
]

const PlayerArt := preload("res://scripts/player_art.gd")

# ======================================================================================
# Signals
# ======================================================================================
## Emitted for every Animator timing event of a step: kind in
## footstep / skid / bump / takeoff / apex / landed / swim_stroke.
signal anim_event(kind: String, data: Dictionary)
## Bevy `PlayerFxEvent`-like events (render-only, for the FX layer): kind in
## takeoff / apex / skid / bump / footstep / land / water_step / water_stroke.
signal fx_event(kind: String, data: Dictionary)

# ======================================================================================
# State (Explorer, runtime.rs:161-232)
# ======================================================================================
## Ground-plane feet position (world px, x right, y DOWN).
var pos: Vector2 = Vector2.ZERO
## Dir8 facing index 0..7 (clockwise from Down).
var facing: int = DIR_DOWN
## Actual ground movement happened this frame.
var moving: bool = false
## Visual-only hop offset above the ground (never affects traversal).
var jump_z: float = 0.0
var jump_vel: float = 0.0
## Active cliff drop (empty = none): {from, landing, t, duration, arc_h}.
var fall: Dictionary = {}
## Clip/frame state machine (anim.rs).
var anim: Animator = Animator.new()
## Procedural ground locomotion (locomotion.rs).
var locomotion: Locomotion = Locomotion.new()
## Normalized water depth under the feet (0 on dry land).
var water_depth: float = 0.0
## WaterPosture derived from `water_depth`.
var posture: int = DRY
## Grounded in ankle/knee/waist water (depth-scaled wade crop applies).
var wading: bool = false
## Grounded in deep water (floating; swim clips + swim rules active).
var swimming: bool = false
## Walk/Run gait from Locomotion.update_gait this frame.
var running_gait: bool = false
## Last frame's Animator events ({footstep, skid, bump, takeoff, apex, landed, swim_stroke}).
var last_events: Dictionary = Animator.empty_events()
## Last frame's FX events (array of {"kind": String, "data": Dictionary}).
var last_fx_events: Array = []

## Bound core (setup(core)); null -> flat dry ground.
var water_core = null
## Poll physical keys in _physics_process (WASD/arrows, Shift, Space edge). Tests: false.
var auto_step: bool = true
## Whole-pixel camera focus (WorldCamera.snapped). Sprites snap relative to it.
var camera_snapped: Vector2 = Vector2.ZERO
## Draw the contact-shadow sprite (Bevy's world sync_visuals hides it; default off).
var show_contact_shadow: bool = false

## Child sprites (created lazily by `_ensure_visuals`).
var body: Sprite2D = null
var submerged: Sprite2D = null
var shadow: Sprite2D = null

var _manifest: Dictionary = {}
var _atlas_ready: bool = false
var _atlas_texture: ImageTexture = null
var _shadow_textures: Array = []
var _frame: Dictionary = {}
var _flat_core = _FlatCore.new()
var _fallback = FallbackWalker.new()
var _jump_was_down: bool = false


class _FlatCore:
	extends RefCounted
	## Boundless dry flat ground used when no core is bound/passed (height z = 0, no water).

	func height_at(_x: float, _y: float) -> float:
		return 0.0

	func is_cliff_at(_x: float, _y: float) -> bool:
		return false

	func water_depth_at(_x: float, _y: float) -> float:
		return 0.0

	func biome_at(_x: float, _y: float) -> int:
		return 0


# ======================================================================================
# Animator — port of PlayerAnimator (src/smooth_terrain/anim.rs:156-638)
# ======================================================================================
class Animator:
	extends RefCounted
	## Pure animation state machine. Inputs are facts the body reports (moved, sprinted,
	## jumped, landed, fell...); outputs are clip + frame + timing events. 8-way facing is
	## applied by the caller. Self-contained (no outer-class references).

	const IDLE: int = 0
	const IDLE_BLINK: int = 1
	const IDLE_LOOK: int = 2
	const WALK: int = 3
	const RUN: int = 4
	const TURN: int = 5
	const JUMP_TAKEOFF: int = 6
	const JUMP_RISE: int = 7
	const JUMP_APEX: int = 8
	const JUMP_FALL: int = 9
	const LAND: int = 10
	const SWIM_IDLE: int = 11
	const SWIM: int = 12
	const CLIP_FRAMES: Array = [4, 1, 2, 6, 6, 2, 2, 1, 1, 2, 2, 4, 6]
	const CLIP_NAMES: Array = [
		"Idle", "IdleBlink", "IdleLook", "Walk", "Run", "Turn", "JumpTakeoff", "JumpRise",
		"JumpApex", "JumpFall", "Land", "SwimIdle", "Swim",
	]

	## anim.rs:25-54.
	const WALK_CYCLE_PX: float = 32.0
	const RUN_CYCLE_PX: float = 44.0
	const TAKEOFF_TIME: float = 0.10
	const APEX_BAND: float = 24.0
	const FALL_FRAME_TIME: float = 0.10
	const IDLE_FRAME_TIME: float = 0.22
	const BLINK_TIME: float = 0.13
	const LOOK_FRAME_TIME: float = 0.32
	const TURN_TIME: float = 0.11
	const TURN_COOLDOWN: float = 0.28
	const BUMP_INTERVAL: float = 0.36
	const DIR_REVERSAL_MEMORY: float = 0.16
	const SWIM_CYCLE_PX: float = 30.0
	const SWIM_IDLE_FRAME_TIME: float = 0.26
	## anim.rs:293 — update() clamps dt to 0.05 s.
	const DT_MAX: float = 0.05
	const SIDE_LEFT: int = 0
	const SIDE_RIGHT: int = 1
	## Back-facing Dir8 indices (Up, UpLeft, UpRight): eyes hidden -> skip idle blink/glance.
	const BACK_FACINGS: Array = [3, 4, 5]

	const GROUND: int = 0
	const M_TURN: int = 1
	const TAKEOFF: int = 2
	const AIR: int = 3
	const CLIFF: int = 4
	const M_LAND: int = 5
	const SWIM_MODE: int = 6

	var mode: int = 0
	var clip: int = 0
	var frame: int = 0
	var takeoff_timer: float = 0.0
	var air_clock: float = 0.0
	var apex_emitted: bool = false
	var land_timer: float = 0.0
	var land_total: float = 0.0
	var turn_timer: float = 0.0
	var turn_cooldown: float = 0.0
	var bump_cooldown: float = 0.0
	var stride_phase: float = 0.0
	var has_last_dir: bool = false
	var last_dir: Vector2 = Vector2.ZERO
	var last_move_age: float = 0.0
	var next_step_side: int = 0
	var idle_active: bool = false
	var idle_clock: float = 0.0
	var blink_timer: float = 0.0
	var look_timer: float = 0.0
	var look_total: float = 0.0
	var next_blink_at: float = 1.8
	var next_look_at: float = 5.0
	var rng: int = 0x9E3779B9
	var swim_phase: float = 0.0
	var swim_idle_clock: float = 0.0
	var next_stroke_side: int = 0

	func _init() -> void:
		reset()

	## Full reset (seed / biome teleport): the exact field values of PlayerAnimator::new().
	func reset() -> void:
		mode = GROUND
		clip = IDLE
		frame = 0
		takeoff_timer = 0.0
		air_clock = 0.0
		apex_emitted = false
		land_timer = 0.0
		land_total = 0.0
		turn_timer = 0.0
		turn_cooldown = 0.0
		bump_cooldown = 0.0
		stride_phase = 0.0
		has_last_dir = false
		last_dir = Vector2.ZERO
		last_move_age = 0.0
		next_step_side = SIDE_LEFT
		idle_active = false
		idle_clock = 0.0
		blink_timer = 0.0
		look_timer = 0.0
		look_total = 0.0
		next_blink_at = 1.8
		next_look_at = 5.0
		rng = 0x9E3779B9
		swim_phase = 0.0
		swim_idle_clock = 0.0
		next_stroke_side = SIDE_LEFT

	## Clip + frame index to draw this frame (facing is applied by the caller).
	func current() -> Vector2i:
		return Vector2i(clip, frame)

	## True while a scripted cliff drop or hop is in its air phases.
	func is_airborne() -> bool:
		return mode == TAKEOFF or mode == AIR or mode == CLIFF

	## True while the landing squash/recover one-shot holds input animation.
	func is_landing() -> bool:
		return mode == M_LAND

	## True while the swim state owns the body (deep water, grounded).
	func is_swimming() -> bool:
		return mode == SWIM_MODE

	## Swim stroke phase in radians (distance-synced; Swim maps TAU onto its 6 frames).
	func swim_phase_rad() -> float:
		return swim_phase

	## Stride phase in radians (distance-synced; Walk/Run map TAU onto their 6 frames).
	func stride_phase_rad() -> float:
		return stride_phase

	## A fresh events dictionary (all "nothing happened").
	static func empty_events() -> Dictionary:
		return {"footstep": null, "skid": false, "bump": false, "takeoff": false, "apex": false, "landed": null, "swim_stroke": -1}

	## Convenience input for a grounded, standing frame.
	static func idle_input(facing_dir: int = 0) -> Dictionary:
		return {
			"facing": facing_dir, "moving": false, "sprinting": false, "dir": Vector2.ZERO,
			"moved": 0.0, "intended": 0.0, "jump_started": false, "jump_vel": 0.0,
			"cliff_falling": false, "landed": null, "swimming": false,
		}

	## Convenience input for a stationary swimming frame.
	static func swim_idle_input(facing_dir: int = 0) -> Dictionary:
		var i: Dictionary = idle_input(facing_dir)
		i["swimming"] = true
		return i

	func _set_clip(clip_id: int, frame_idx: int) -> void:
		clip = clip_id
		frame = frame_idx % int(CLIP_FRAMES[clip_id])

	## xorshift32 PRNG -> [0, 1) (anim.rs:281-288).
	func _rand01() -> float:
		var x: int = rng
		x = (x ^ ((x << 13) & 0xFFFFFFFF)) & 0xFFFFFFFF
		x = (x ^ (x >> 17)) & 0xFFFFFFFF
		x = (x ^ ((x << 5) & 0xFFFFFFFF)) & 0xFFFFFFFF
		rng = x
		return float(x & 0x00FFFFFF) / 16777216.0

	## Advance the state machine one frame (anim.rs:292-469). `dt` is clamped to 0.05 s.
	func update(dt: float, input: Dictionary) -> Dictionary:
		var d: float = clampf(dt, 0.0, DT_MAX)
		var ev: Dictionary = empty_events()
		turn_cooldown = maxf(turn_cooldown - d, 0.0)
		bump_cooldown = maxf(bump_cooldown - d, 0.0)
		var facing_dir: int = int(input.get("facing", 0))
		var in_moving: bool = bool(input.get("moving", false))
		var in_sprinting: bool = bool(input.get("sprinting", false))
		var in_dir: Vector2 = input.get("dir", Vector2.ZERO)
		var in_moved: float = float(input.get("moved", 0.0))
		var in_intended: float = float(input.get("intended", 0.0))
		var in_jump_started: bool = bool(input.get("jump_started", false))
		var in_jump_vel: float = float(input.get("jump_vel", 0.0))
		var in_cliff: bool = bool(input.get("cliff_falling", false))
		var in_landed = input.get("landed", null)
		var in_swimming: bool = bool(input.get("swimming", false))

		# Cliff-fall and landing are discrete facts from the runtime: they win over any
		# ground/idle state so the first frame is never swallowed.
		if in_cliff:
			if mode != CLIFF:
				mode = CLIFF
				air_clock = 0.0
			idle_active = false
			idle_clock = 0.0
			has_last_dir = false
			last_move_age = 0.0
			air_clock += d
			var fall_frames: int = int(CLIP_FRAMES[JUMP_FALL])
			var f0: int = int(floor(air_clock / FALL_FRAME_TIME)) % fall_frames
			_set_clip(JUMP_FALL, f0)
			return ev

		# Swimming owns the body while the explorer floats in deep water.
		if in_swimming:
			if mode != SWIM_MODE:
				mode = SWIM_MODE
				idle_active = false
				idle_clock = 0.0
				has_last_dir = false
				last_move_age = 0.0
				turn_timer = 0.0
				land_timer = 0.0
				takeoff_timer = 0.0
				swim_idle_clock = 0.0
				swim_phase = 0.0
			blink_timer = 0.0
			look_timer = 0.0
			if in_moving and in_moved > 0.0001:
				swim_idle_clock = 0.0
				var before: float = swim_phase
				swim_phase += in_moved * (TAU / SWIM_CYCLE_PX)
				if swim_phase > TAU * 1024.0:
					swim_phase -= TAU * 1024.0
				# One catch per half cycle (two per stroke cycle), alternating arms.
				var a: int = int(floor(before / PI))
				var b: int = int(floor(swim_phase / PI))
				if b > a:
					var side: int = next_stroke_side
					next_stroke_side = SIDE_RIGHT if side == SIDE_LEFT else SIDE_LEFT
					ev["swim_stroke"] = side
				_set_clip(SWIM, frame_from_phase(SWIM, swim_phase))
			else:
				swim_idle_clock += d
				var count: int = maxi(int(CLIP_FRAMES[SWIM_IDLE]), 1)
				var f: int = int(floor(swim_idle_clock / SWIM_IDLE_FRAME_TIME)) % count
				_set_clip(SWIM_IDLE, f)
			return ev
		if mode == SWIM_MODE:
			# Stepped out of deep water: the ground machine resumes immediately.
			mode = GROUND
			idle_active = false
			idle_clock = 0.0
			blink_timer = 0.0
			look_timer = 0.0

		if in_landed != null:
			var land: Dictionary = in_landed
			var impact: float = clampf(float(land.get("impact", 0.0)), 0.0, 1.0)
			var heavy: bool = bool(land.get("heavy", false))
			var total: float = (0.20 + 0.10 * impact) if heavy else (0.12 + 0.10 * impact)
			mode = M_LAND
			land_total = total
			land_timer = total
			turn_timer = 0.0
			idle_active = false
			idle_clock = 0.0
			has_last_dir = false
			last_move_age = 0.0
			ev["landed"] = {"impact": impact, "heavy": heavy}
			_set_clip(LAND, 0)
			return ev

		if in_jump_started:
			mode = TAKEOFF
			takeoff_timer = TAKEOFF_TIME
			air_clock = 0.0
			apex_emitted = false
			turn_timer = 0.0
			idle_active = false
			idle_clock = 0.0
			has_last_dir = false
			last_move_age = 0.0
			ev["takeoff"] = true
			_set_clip(JUMP_TAKEOFF, 0)
			return ev

		match mode:
			CLIFF:
				# The runtime stopped reporting a cliff fall without a landing event.
				mode = GROUND
				idle_active = false
				_ground_update(d, input, ev, facing_dir, in_moving, in_sprinting, in_dir, in_moved, in_intended)
			TAKEOFF:
				takeoff_timer -= d
				air_clock += d
				if takeoff_timer > 0.0:
					var f1: int = 0 if takeoff_timer > TAKEOFF_TIME * 0.5 else 1
					_set_clip(JUMP_TAKEOFF, f1)
				else:
					mode = AIR
					_apply_air_clip(in_jump_vel, ev)
			AIR:
				air_clock += d
				_apply_air_clip(in_jump_vel, ev)
			M_LAND:
				land_timer -= d
				if land_timer <= 0.0:
					mode = GROUND
					idle_active = false
					_ground_update(d, input, ev, facing_dir, in_moving, in_sprinting, in_dir, in_moved, in_intended)
				else:
					var elapsed: float = land_total - land_timer
					var f2: int = 0 if elapsed < land_total * 0.55 else 1
					_set_clip(LAND, f2)
			M_TURN:
				turn_timer -= d
				if in_moving and in_moved > 0.0001:
					_advance_stride(in_sprinting, in_moved, false, ev)
					var dn = _normalized_dir(in_dir)
					if dn != null:
						last_dir = dn
						has_last_dir = true
				if turn_timer > 0.0 and in_moving:
					var f3: int = 0 if turn_timer > TURN_TIME * 0.5 else 1
					_set_clip(TURN, f3)
				else:
					mode = GROUND
					_ground_update(d, input, ev, facing_dir, in_moving, in_sprinting, in_dir, in_moved, in_intended)
			_:
				# GROUND (and a defensive SWIM fallback): _ground_update reads `input`
				# directly, so pass it through via `_g_update`.
				_ground_update(d, input, ev, facing_dir, in_moving, in_sprinting, in_dir, in_moved, in_intended)
		return ev

	## Pick rise / apex / fall from vertical speed. Apex fires once per hop (anim.rs:472-486).
	func _apply_air_clip(jump_vel: float, ev: Dictionary) -> void:
		if jump_vel > APEX_BAND:
			_set_clip(JUMP_RISE, 0)
		elif jump_vel >= -APEX_BAND:
			if not apex_emitted:
				apex_emitted = true
				ev["apex"] = true
			_set_clip(JUMP_APEX, 0)
		else:
			var fall_frames: int = int(CLIP_FRAMES[JUMP_FALL])
			var f: int = int(floor(air_clock / FALL_FRAME_TIME)) % fall_frames
			_set_clip(JUMP_FALL, f)

	func _ground_update(d: float, input: Dictionary, ev: Dictionary, facing_dir: int, in_moving: bool, in_sprinting: bool, in_dir: Vector2, in_moved: float, in_intended: float) -> void:
		var dir = _normalized_dir(in_dir)

		if in_moving and in_moved > 0.0001:
			last_move_age = 0.0
			idle_active = false
			idle_clock = 0.0
			blink_timer = 0.0
			look_timer = 0.0

			# Sharp reversal: play the short Turn/skid one-shot while still moving.
			if has_last_dir and dir != null:
				var dot: float = last_dir.x * dir.x + last_dir.y * dir.y
				if dot < -0.45 and turn_cooldown <= 0.0:
					mode = M_TURN
					turn_timer = TURN_TIME
					turn_cooldown = TURN_COOLDOWN
					_advance_stride(in_sprinting, in_moved, false, ev)
					last_dir = dir
					has_last_dir = true
					ev["skid"] = true
					_set_clip(TURN, 0)
					return
			if dir != null:
				last_dir = dir
				has_last_dir = true

			var run: bool = in_sprinting
			_advance_stride(in_sprinting, in_moved, true, ev)
			var clip_id: int = RUN if run else WALK
			_set_clip(clip_id, frame_from_phase(clip_id, stride_phase))
			return

		# No actual movement this frame. Keep the previous direction briefly (tap reverse).
		last_move_age += d
		if last_move_age > DIR_REVERSAL_MEMORY:
			has_last_dir = false

		# Holding movement into a cliff/wall: braced contact pose + periodic bump scuff.
		if in_intended > 0.02 and in_moved < in_intended * 0.25:
			idle_active = false
			idle_clock = 0.0
			blink_timer = 0.0
			look_timer = 0.0
			if bump_cooldown <= 0.0:
				bump_cooldown = BUMP_INTERVAL
				ev["bump"] = true
			_set_clip(WALK, 0)
			return

		_idle_update(d, facing_dir)

	## Advance stride phase by actual moved distance (anim.rs:552-579).
	func _advance_stride(sprinting: bool, moved: float, emit: bool, ev: Dictionary) -> bool:
		var cycle: float = RUN_CYCLE_PX if sprinting else WALK_CYCLE_PX
		var before: float = stride_phase
		stride_phase += moved * (TAU / cycle)
		if stride_phase > TAU * 1024.0:
			stride_phase -= TAU * 1024.0
		if not emit:
			return false
		var a: int = int(floor(before / PI))
		var b: int = int(floor(stride_phase / PI))
		if b > a:
			var side: int = next_step_side
			next_step_side = SIDE_RIGHT if side == SIDE_LEFT else SIDE_LEFT
			ev["footstep"] = {"run": sprinting, "side": side}
			return true
		return false

	## (anim.rs:581-585) 0-based frame of `clip_id` for a phase in radians.
	static func frame_from_phase(clip_id: int, phase: float) -> int:
		var count: int = maxi(int(CLIP_FRAMES[clip_id]), 1)
		var p: float = fposmod(phase, TAU)
		return int(floor((p / TAU) * count)) % count

	## (anim.rs:640-647) Normalised direction, or null for zero / tiny / non-finite input.
	static func _normalized_dir(dir: Vector2) -> Variant:
		if not is_finite(dir.x) or not is_finite(dir.y):
			return null
		var len: float = sqrt(dir.x * dir.x + dir.y * dir.y)
		if len > 0.0001:
			return dir / len
		return null

	## Idle breathing + scheduled blink and glance (anim.rs:591-637).
	func _idle_update(d: float, facing_dir: int) -> void:
		if not idle_active:
			idle_active = true
			idle_clock = 0.0
			blink_timer = 0.0
			look_timer = 0.0
			next_blink_at = 1.8 + _rand01() * 1.6
			next_look_at = 5.2 + _rand01() * 3.0
		idle_clock += d
		blink_timer = maxf(blink_timer - d, 0.0)
		look_timer = maxf(look_timer - d, 0.0)

		if blink_timer <= 0.0 and idle_clock >= next_blink_at:
			if BACK_FACINGS.has(facing_dir):
				# No visible eyes when the back is turned: skip the blink and re-arm.
				next_blink_at = idle_clock + 2.6 + _rand01() * 2.8
			else:
				blink_timer = BLINK_TIME
				next_blink_at = idle_clock + 2.6 + _rand01() * 2.8

		if look_timer <= 0.0 and idle_clock >= next_look_at:
			if BACK_FACINGS.has(facing_dir):
				# Eyes are hidden when the back is turned: skip the glance, re-arm.
				next_look_at = idle_clock + 6.5 + _rand01() * 4.5
			else:
				look_total = LOOK_FRAME_TIME * 2.0
				look_timer = look_total
				next_look_at = idle_clock + 6.5 + _rand01() * 4.5

		if blink_timer > 0.0:
			_set_clip(IDLE_BLINK, 0)
		elif look_timer > 0.0:
			var elapsed: float = look_total - look_timer
			var f: int = 0 if elapsed < LOOK_FRAME_TIME else 1
			_set_clip(IDLE_LOOK, f)
		else:
			var count: int = maxi(int(CLIP_FRAMES[IDLE]), 1)
			var f2: int = int(floor(idle_clock / IDLE_FRAME_TIME)) % count
			_set_clip(IDLE, f2)


# ======================================================================================
# Locomotion — port of LocomotionState + pure math (src/smooth_terrain/locomotion.rs)
# ======================================================================================
class Locomotion:
	extends RefCounted
	## Procedural ground locomotion: smoothed velocity, slope-aware speed, Walk/Run gait
	## hysteresis, surface-aware stride distance and the rough-contour steering fan.
	## Self-contained (no outer-class references).

	const ACCEL_RATE: float = 18.0
	const BRAKE_RATE: float = 26.0
	const AIR_CONTROL_RATE: float = 9.0
	const AIR_START_SPEED_FRACTION: float = 0.70
	const AIR_DRAG_RATE: float = 0.6
	const SLOPE_RATE: float = 7.0
	const UPHILL_SLOWDOWN: float = 0.26
	const DOWNHILL_BOOST: float = 0.08
	const SLOPE_SPEED_MIN: float = 0.68
	const SLOPE_SPEED_MAX: float = 1.12
	const RUN_ENTER_SPEED: float = 86.0
	const RUN_EXIT_SPEED: float = 80.0
	const STOP_SPEED: float = 0.5
	const DOWNHILL_STRIDE_WEIGHT: float = 0.35
	const STEER_ANGLES: Array = [0.28, -0.28, 0.56, -0.56]
	const STEER_ANGLE_PENALTY: float = 0.20
	const STEER_DIRECT_ACCEPT: float = 0.90
	const MAX_INTEGRATE_DT: float = 0.1

	## Input-driven ground velocity in world px/s (collision-reflected).
	var velocity: Vector2 = Vector2.ZERO
	## Smoothed terrain slope speed factor (1.0 on flat ground).
	var slope_factor: float = 1.0
	## Run/Walk gait hysteresis flag.
	var running: bool = false

	## Full reset for seed/biome teleport or respawn (locomotion.rs:201-203).
	func reset() -> void:
		velocity = Vector2.ZERO
		slope_factor = 1.0
		running = false

	## Hard stop for cliff-drop starts/landings, typing, or a blocked hop (locomotion.rs:207-211).
	func stop() -> void:
		velocity = Vector2.ZERO
		slope_factor = 1.0
		running = false

	## Current input-driven speed in px/s.
	func speed() -> float:
		return velocity.length()

	## Slope speed factor for a terrain gradient (dz/dx, dz/dy) and travel direction
	## (locomotion.rs:134-146).
	static func slope_factor_target(gradient: Vector2, dir: Vector2) -> float:
		if not is_finite(gradient.x) or not is_finite(gradient.y) or not is_finite(dir.x) or not is_finite(dir.y):
			return 1.0
		if dir.length_squared() <= 1.0e-8:
			return 1.0
		var d: Vector2 = dir.normalized()
		var along: float = clampf(gradient.dot(d), -1.5, 1.5)
		var factor: float
		if along >= 0.0:
			factor = 1.0 - UPHILL_SLOWDOWN * along
		else:
			factor = 1.0 + DOWNHILL_BOOST * (-along)
		return clampf(factor, SLOPE_SPEED_MIN, SLOPE_SPEED_MAX)

	## Surface-aware stride distance (locomotion.rs:151-169): uphill uses the full 3D path
	## length, downhill only DOWNHILL_STRIDE_WEIGHT of the excess. dz = signed height change.
	static func stride_distance(ground_delta: Vector2, dz: float) -> float:
		var ground: float = ground_delta.length()
		if not is_finite(ground) or ground <= 1.0e-6:
			return 0.0
		var z: float = clampf(dz, -64.0, 64.0) if is_finite(dz) else 0.0
		var surface: float = sqrt(ground * ground + z * z)
		var extra: float = maxf(surface - ground, 0.0)
		var weighted: float = extra if z >= 0.0 else extra * DOWNHILL_STRIDE_WEIGHT
		return ground + weighted

	## Steering fan: direct step, ±16°/±32° rotations, axis-slide fallbacks for diagonals
	## (locomotion.rs:91-129). Each entry: {"step": Vector2, "penalty": float, "direct": bool}.
	static func steer_candidates(delta: Vector2) -> Array:
		var len: float = delta.length()
		if not is_finite(len) or len <= 1.0e-6:
			return []
		var out: Array = []
		out.append({"step": delta, "penalty": 0.0, "direct": true})
		var max_angle: float = 1.0e-3
		for a in STEER_ANGLES:
			max_angle = maxf(max_angle, absf(float(a)))
		for a in STEER_ANGLES:
			var ang: float = float(a)
			var s: float = sin(ang)
			var c: float = cos(ang)
			var step := Vector2(delta.x * c - delta.y * s, delta.x * s + delta.y * c)
			out.append({"step": step, "penalty": STEER_ANGLE_PENALTY * absf(ang) / max_angle, "direct": false})
		# Axis-separated slide fallback: only meaningful for diagonal steps.
		if absf(delta.x) > 1.0e-6 and absf(delta.y) > 1.0e-6:
			for step2 in [Vector2(delta.x, 0.0), Vector2(0.0, delta.y)]:
				var cosv: float = clampf(step2.dot(delta) / (step2.length() * len), -1.0, 1.0)
				var angle: float = acos(cosv)
				out.append({"step": step2, "penalty": STEER_ANGLE_PENALTY * minf(angle / max_angle, 1.6), "direct": false})
		return out

	## Integrate one frame toward `dir * speed` (locomotion.rs:226-308). Returns the
	## tentative ground-plane displacement for this frame before collision resolution.
	func integrate(dt: float, dir: Vector2, speed: float, gradient: Vector2, grounded: bool) -> Vector2:
		if not is_finite(dt) or dt <= 0.0:
			return Vector2.ZERO
		var d: float = minf(dt, MAX_INTEGRATE_DT)
		if not is_finite(dir.x) or not is_finite(dir.y):
			return Vector2.ZERO
		var dr: Vector2 = dir.normalized() if dir.length_squared() > 1.0e-8 else Vector2.ZERO
		var sp: float = maxf(speed, 0.0) if is_finite(speed) else 0.0

		var slope_k: float = 1.0 - exp(-SLOPE_RATE * d)
		if not grounded:
			# Airborne: keep horizontal momentum. Held input rotates the heading gently
			# without shrinking its magnitude (start-from-rest floor); no input = light drag.
			slope_factor += (1.0 - slope_factor) * slope_k
			var steer_k: float = 1.0 - exp(-AIR_CONTROL_RATE * d)
			if dr != Vector2.ZERO:
				var speed_now: float = velocity.length()
				var floor_s: float = sp * AIR_START_SPEED_FRACTION
				var target_mag: float = maxf(speed_now, floor_s)
				if speed_now > 1.0e-4:
					var heading: Vector2 = velocity / speed_now
					# perp_dot(a, b) = a.x*b.y - a.y*b.x (Bevy Vec2::perp_dot).
					var angle: float = atan2(heading.x * dr.y - heading.y * dr.x, heading.dot(dr))
					var s: float = sin(angle * steer_k)
					var c: float = cos(angle * steer_k)
					var new_heading := Vector2(heading.x * c - heading.y * s, heading.x * s + heading.y * c)
					velocity = new_heading * (speed_now + (target_mag - speed_now) * steer_k)
				else:
					velocity = dr * (floor_s * steer_k)
			else:
				velocity *= exp(-AIR_DRAG_RATE * d)
			return velocity * d

		# Slope factor follows the intended heading (or residual velocity while braking),
		# low-passed so rough micro-slopes do not chatter speed.
		var heading2 := Vector2.ZERO
		if dr != Vector2.ZERO:
			heading2 = dr
		elif velocity.length_squared() > 1.0e-8:
			heading2 = velocity.normalized()
		var target_factor: float = 1.0
		if heading2 != Vector2.ZERO and is_finite(gradient.x) and is_finite(gradient.y):
			target_factor = slope_factor_target(gradient, heading2)
		slope_factor += (target_factor - slope_factor) * slope_k

		var desired: Vector2 = dr * (sp * slope_factor)
		var rate: float = ACCEL_RATE if desired.length_squared() > 0.0 else BRAKE_RATE
		var velocity_k: float = 1.0 - exp(-rate * d)
		velocity += (desired - velocity) * velocity_k
		if desired == Vector2.ZERO and velocity.length_squared() < STOP_SPEED * STOP_SPEED:
			velocity = Vector2.ZERO
		return velocity * d

	## Reconcile velocity with the actual input-driven displacement (locomotion.rs:314-322).
	func confirm_walk(dt: float, walk_delta: Vector2) -> void:
		if not is_finite(dt) or dt <= 0.0:
			return
		if not is_finite(walk_delta.x) or not is_finite(walk_delta.y):
			return
		velocity = walk_delta / maxf(dt, 1.0e-4)
		if velocity.length_squared() < STOP_SPEED * STOP_SPEED:
			velocity = Vector2.ZERO

	## Walk/Run gait hysteresis (locomotion.rs:328-336).
	func update_gait(speed: float, sprint_intent: bool) -> bool:
		if sprint_intent and speed >= RUN_ENTER_SPEED:
			running = true
		if speed < RUN_EXIT_SPEED:
			running = false
		return running


# ======================================================================================
# FallbackWalker — approximate port of crates/terrain_smooth/src/movement.rs
# ======================================================================================
class FallbackWalker:
	extends RefCounted
	## Pure-GDScript approximation of `terrain_smooth::{try_step, advance_explorer,
	## slide_to_rest}` used when the core does not implement `move_explorer`. It follows
	## the crate rules: axis-separated substeps <= 2 px, 9x5 feet box, structural cliffs
	## (`is_cliff_at`), STEP_UP=4.0 / STEP_DOWN=4.5 / WALK_SLOPE_MAX=4.5 height tolerances,
	## drops resolved by sliding downhill to a clear landing. Differences (documented in
	## 09d): the walk slope limit is always WALK_SLOPE_MAX (no per-sample ramp mask), the
	## cliff predicate falls back to "gradient > WALK_SLOPE_MAX" when the core has no
	## `is_cliff_at`, and the landing search uses the same constants/config as the crate but
	## could pick a slightly different pixel on pathological terrain.

	const WALK: int = 0
	const DROP: int = 1
	const BLOCKED: int = 2

	const FEET_HALF_W: float = 4.5
	const FEET_HALF_H: float = 2.5
	const MAX_SUBSTEP_PX: float = 2.0
	const STEP_UP: float = 4.0
	const STEP_DOWN: float = 4.5
	const WALK_SLOPE_MAX: float = 4.5
	const EXIT_STEP_PX: float = 1.2
	const GRAD_EPS: float = 0.25

	func _h(core, x: float, y: float) -> float:
		var v = core.height_at(x, y)
		if v == null:
			return 0.0
		var f: float = float(v)
		return f if is_finite(f) else 0.0

	func _gradient(core, x: float, y: float) -> Vector2:
		if core != null and core.has_method("gradient_at"):
			var g = core.gradient_at(x, y)
			if g is Vector2 and is_finite(g.x) and is_finite(g.y):
				return g
			if g is Array and g.size() >= 2:
				return Vector2(float(g[0]), float(g[1]))
		var e: float = GRAD_EPS
		return Vector2(
			(_h(core, x + e, y) - _h(core, x - e, y)) / (2.0 * e),
			(_h(core, x, y + e) - _h(core, x, y - e)) / (2.0 * e))

	func _cliff(core, x: float, y: float) -> bool:
		if core != null and core.has_method("is_cliff_at"):
			return bool(core.is_cliff_at(x, y))
		return _gradient(core, x, y).length() > WALK_SLOPE_MAX

	static func feet_offsets() -> Array:
		var w: float = FEET_HALF_W
		var h: float = FEET_HALF_H
		return [
			Vector2(-w, -h), Vector2(w, -h), Vector2(-w, h), Vector2(w, h),
			Vector2(-w, 0.0), Vector2(w, 0.0), Vector2(0.0, -h), Vector2(0.0, h),
			Vector2(-w * 0.5, -h * 0.5), Vector2(w * 0.5, -h * 0.5),
			Vector2(-w * 0.5, h * 0.5), Vector2(w * 0.5, h * 0.5),
		]

	func _segment_steep(core, a: Vector2, b: Vector2) -> bool:
		for f in [0.25, 0.5, 0.75, 1.0]:
			var x: float = a.x + (b.x - a.x) * float(f)
			var y: float = a.y + (b.y - a.y) * float(f)
			if _cliff(core, x, y):
				return true
		return false

	## (movement.rs:423-485) shared by try_step and the feet-box corner probes.
	func try_step_local(core, from: Vector2, to: Vector2) -> int:
		var z0: float = _h(core, from.x, from.y)
		var z1: float = _h(core, to.x, to.y)
		var dx: float = to.x - from.x
		var dy: float = to.y - from.y
		var length: float = sqrt(dx * dx + dy * dy)
		var walk_to: float = WALK_SLOPE_MAX
		if z1 > z0 + STEP_UP + walk_to * length:
			return BLOCKED
		if _cliff(core, to.x, to.y):
			return DROP if z1 < z0 - 0.05 else BLOCKED
		if length > 0.55:
			var n: int = int(ceil(length / 0.5))
			var prev: float = z0
			var falling: bool = z1 < z0 - 0.75
			var steep_inner: bool = false
			for i in range(1, n):
				var t: float = float(i) / float(n)
				var px: float = from.x + dx * t
				var py: float = from.y + dy * t
				var zi: float = _h(core, px, py)
				if zi > z0 + STEP_UP + walk_to * length * t:
					return BLOCKED
				if zi > prev + 0.02:
					falling = false
				prev = zi
				if _cliff(core, px, py):
					steep_inner = true
			if steep_inner:
				return DROP if falling else BLOCKED
		if z1 < z0 - (STEP_DOWN + walk_to * length):
			return DROP
		return WALK

	func _downhill_dir(core, p: Vector2) -> Vector3:
		var g: Vector2 = _gradient(core, p.x, p.y)
		var mag: float = g.length()
		if not is_finite(mag) or mag <= 1.0e-4:
			return Vector3(0.0, 0.0, 0.0)
		return Vector3(-g.x / mag, -g.y / mag, mag)

	func _descend(core, p: Vector2, max_steps: int) -> Vector2:
		for _i in range(max_steps):
			var d: Vector3 = _downhill_dir(core, p)
			if d.z <= 1.0:
				break
			p.x += d.x * 0.7
			p.y += d.y * 0.7
		return p

	func landing_clear(core, p: Vector2) -> bool:
		if _cliff(core, p.x, p.y):
			return false
		for off in feet_offsets():
			if _cliff(core, p.x + off.x, p.y + off.y):
				return false
		return true

	func _corner_wall(core, centre: Vector2, corner: Vector2) -> bool:
		if _h(core, corner.x, corner.y) <= _h(core, centre.x, centre.y) + 0.05:
			return false
		if not _segment_steep(core, centre, corner):
			return false
		return try_step_local(core, centre, corner) == BLOCKED

	func _corners_clean(core, from: Vector2, candidate: Vector2) -> bool:
		for off in [Vector2(-FEET_HALF_W, -FEET_HALF_H), Vector2(FEET_HALF_W, -FEET_HALF_H), Vector2(-FEET_HALF_W, FEET_HALF_H), Vector2(FEET_HALF_W, FEET_HALF_H)]:
			var corner := Vector2(candidate.x + off.x, candidate.y + off.y)
			if not _corner_wall(core, candidate, corner):
				continue
			var old_corner := Vector2(from.x + off.x, from.y + off.y)
			if try_step_local(core, from, old_corner) != BLOCKED:
				return false
		return true

	## Axis-separated walking move without drops (movement.rs:574-600). Returns Vector2 or null.
	func walk_local(core, from: Vector2, delta: Vector2) -> Variant:
		var p: Vector2 = from
		var walked: bool = false
		for axis in [[delta.x, 0.0], [0.0, delta.y]]:
			var total: float = float(axis[0]) if float(axis[0]) != 0.0 else float(axis[1])
			if total == 0.0:
				continue
			var steps: int = maxi(int(ceil(absf(total) / MAX_SUBSTEP_PX)), 1)
			var step: float = total / float(steps)
			for _i in range(steps):
				var candidate := Vector2(p.x + (step if float(axis[0]) != 0.0 else 0.0), p.y + (step if float(axis[1]) != 0.0 else 0.0))
				if try_step_local(core, p, candidate) != WALK:
					break
				if not _corners_clean(core, p, candidate):
					break
				p = candidate
				walked = true
		return p if walked else null

	func landing_has_exit(core, p: Vector2) -> bool:
		if not landing_clear(core, p):
			return false
		for i in range(8):
			var a: float = float(i) * TAU / 8.0
			var delta := Vector2(cos(a) * EXIT_STEP_PX, sin(a) * EXIT_STEP_PX)
			var q = walk_local(core, p, delta)
			if q != null and (q - p).length() > EXIT_STEP_PX * 0.5:
				return true
		return false

	func landing_ready(core, p: Vector2) -> bool:
		return landing_clear(core, p) and landing_has_exit(core, p)

	## Slide downhill from `start` until the ground is gentle enough to stand on and the
	## 9x5 feet box is clear of steep faces (movement.rs:338-411). null if no landing.
	func slide_to_rest(core, start: Vector2) -> Variant:
		var p: Vector2 = start
		p = _descend(core, p, 2400)

		for _outer in range(128):
			if landing_ready(core, p):
				return p
			var v := Vector2.ZERO
			for off in feet_offsets():
				var c := Vector2(p.x + off.x, p.y + off.y)
				if not _segment_steep(core, p, c):
					continue
				var best_g: float = 0.0
				var best := Vector3.ZERO
				for f in [0.25, 0.5, 0.75, 1.0]:
					var m := Vector2(p.x + off.x * float(f), p.y + off.y * float(f))
					var dd: Vector3 = _downhill_dir(core, m)
					if dd.z > best_g:
						best_g = dd.z
						best = dd
				if best_g > 0.0:
					v.x += best.x
					v.y += best.y
				else:
					var l: float = maxf(sqrt(off.x * off.x + off.y * off.y), 1.0e-3)
					v.x -= off.x / l
					v.y -= off.y / l
			if v.length() < 1.0e-4:
				var dc: Vector3 = _downhill_dir(core, p)
				if dc.z > 0.0:
					v = Vector2(dc.x, dc.y)
				else:
					break
			else:
				v = v.normalized()
			p = Vector2(p.x + v.x * 0.6, p.y + v.y * 0.6)
			p = _descend(core, p, 128)

		if landing_ready(core, p):
			return p

		# Final safety net: scan outward for the nearest clear landing spot, preferring
		# spots at or below the current height.
		var z_here: float = _h(core, p.x, p.y)
		for ring in range(1, 41):
			var r: float = float(ring) * 0.75
			var n: int = maxi(ring * 6, 8)
			var found: bool = false
			var best_z: float = 0.0
			var best_q := Vector2.ZERO
			for i in range(n):
				var a: float = float(i) * TAU / float(n)
				var q := Vector2(p.x + cos(a) * r, p.y + sin(a) * r)
				if landing_ready(core, q) and _h(core, q.x, q.y) <= z_here + STEP_UP:
					var zq: float = _h(core, q.x, q.y)
					if (not found) or zq < best_z:
						found = true
						best_z = zq
						best_q = q
			if found:
				return best_q
		return null

	## One movement query from -> to (movement.rs:488-499).
	func try_step(core, from: Vector2, to: Vector2) -> Dictionary:
		var local: int = try_step_local(core, from, to)
		if local == WALK:
			return {"kind": WALK, "landing": Vector2.ZERO}
		if local == DROP:
			var landing = slide_to_rest(core, to)
			if landing != null:
				return {"kind": DROP, "landing": landing}
			return {"kind": BLOCKED, "landing": Vector2.ZERO}
		return {"kind": BLOCKED, "landing": Vector2.ZERO}

	## advance_explorer (movement.rs:612-653): axis-separated substeps <= 2 px.
	## Returns {"pos": Vector2, "drop": null | {"from": Vector2, "landing": Vector2}}.
	func advance(core, from: Vector2, dx: float, dy: float) -> Dictionary:
		var p: Vector2 = from
		var drop = null
		var stopped: bool = false
		for axis in [[dx, 0.0], [0.0, dy]]:
			if stopped:
				break
			var total: float = float(axis[0]) if float(axis[0]) != 0.0 else float(axis[1])
			if total == 0.0:
				continue
			var steps: int = maxi(int(ceil(absf(total) / MAX_SUBSTEP_PX)), 1)
			var step: float = total / float(steps)
			for _i in range(steps):
				var candidate := Vector2(p.x + (step if float(axis[0]) != 0.0 else 0.0), p.y + (step if float(axis[1]) != 0.0 else 0.0))
				var outcome: Dictionary = try_step(core, p, candidate)
				if int(outcome["kind"]) == BLOCKED:
					break
				elif int(outcome["kind"]) == DROP:
					var landing: Vector2 = outcome["landing"]
					drop = {"from": p, "landing": landing}
					p = landing
					stopped = true
					break
				else:
					if _corners_clean(core, p, candidate):
						p = candidate
					else:
						break
		return {"pos": p, "drop": drop}


# ======================================================================================
# Lifecycle
# ======================================================================================
func _ready() -> void:
	_ensure_visuals()
	_update_visuals(_core())


func _physics_process(delta: float) -> void:
	if not auto_step:
		return
	step(delta, _live_input(), _core())


## Binds the world core used by `_physics_process` and by step() when `core` is omitted.
func setup(core) -> void:
	water_core = core
	_ensure_visuals()
	_update_visuals(_core())


## Hard reset (seed/biome teleport / respawn): state exactly as Explorer::new(pos).
func reset(start: Vector2, facing_dir: int = DIR_DOWN) -> void:
	pos = start
	facing = facing_dir
	moving = false
	jump_z = 0.0
	jump_vel = 0.0
	fall = {}
	water_depth = 0.0
	posture = DRY
	wading = false
	swimming = false
	running_gait = false
	last_events = Animator.empty_events()
	last_fx_events = []
	anim.reset()
	locomotion.reset()
	_update_visuals(_core())


## Polls physical keys W/A/S/D + arrows, Shift (sprint), Space (edge). Mirrors the crash-proof
## input of scripts/player.gd (no InputMap actions required).
func _live_input() -> Dictionary:
	var jump_down: bool = Input.is_key_pressed(KEY_SPACE)
	var jump_pressed: bool = jump_down and not _jump_was_down
	_jump_was_down = jump_down
	return {
		"left": Input.is_key_pressed(KEY_A) or Input.is_key_pressed(KEY_LEFT),
		"right": Input.is_key_pressed(KEY_D) or Input.is_key_pressed(KEY_RIGHT),
		"up": Input.is_key_pressed(KEY_W) or Input.is_key_pressed(KEY_UP),
		"down": Input.is_key_pressed(KEY_S) or Input.is_key_pressed(KEY_DOWN),
		"sprint": Input.is_key_pressed(KEY_SHIFT),
		"jump": jump_pressed,
	}


# ======================================================================================
# Static rule helpers (pure; directly testable)
# ======================================================================================

## WaterPosture::from_depth (swim.rs:55-67). NaN / negative depths count as dry.
static func posture_from_depth(depth: float) -> int:
	if not (depth > WATER_DRY_MAX):
		return DRY
	elif depth <= WADE_ANKLE_MAX:
		return ANKLE
	elif depth <= WADE_KNEE_MAX:
		return KNEE
	elif depth <= SWIM_DEPTH:
		return WAIST
	return SWIM


static func is_in_water(p: int) -> bool:
	return p != DRY


static func is_wading_posture(p: int) -> bool:
	return p == ANKLE or p == KNEE or p == WAIST


static func is_swimming_posture(p: int) -> bool:
	return p == SWIM


static func posture_name(p: int) -> String:
	return str(POSTURE_NAMES[clampi(p, 0, 4)])


## WaterPosture::speed_multiplier (swim.rs:108-119).
static func speed_multiplier(p: int, depth: float) -> float:
	match p:
		DRY:
			return 1.0
		ANKLE:
			return 0.86
		KNEE:
			return 0.72
		WAIST:
			var t: float = clampf((depth - WADE_KNEE_MAX) / (SWIM_DEPTH - WADE_KNEE_MAX), 0.0, 1.0)
			return 0.66 - 0.11 * t
		SWIM:
			return SWIM_SPEED_MULT
	return 1.0


## WaterPosture::hop_power (swim.rs:126-133).
static func hop_power(p: int) -> float:
	match p:
		DRY:
			return 1.0
		ANKLE:
			return 0.85
		KNEE:
			return 0.65
	return 0.0


static func can_hop(p: int) -> bool:
	return hop_power(p) > 0.0


## Hop launch velocity at `depth` (swim.rs:198-200).
static func hop_velocity(base: float, depth: float) -> float:
	return base * hop_power(posture_from_depth(depth))


## WaterPosture::current_factor (swim.rs:145-151).
static func current_factor(p: int, depth: float) -> float:
	if p == DRY:
		return 0.0
	if p == SWIM:
		return 0.56
	return 0.18 + 0.28 * clampf(depth / SWIM_DEPTH, 0.0, 1.0)


## swim::current_push (swim.rs:207-225). `flow` is normalized here; flow_speed 0..1.
static func current_push(p: int, depth: float, flow: Vector2, flow_speed: float, dt: float) -> Vector2:
	if not is_in_water(p) or not (flow_speed > 0.05) or not (dt > 0.0):
		return Vector2.ZERO
	var len: float = sqrt(flow.x * flow.x + flow.y * flow.y)
	if not (len > 1.0e-4) or not is_finite(len):
		return Vector2.ZERO
	var speed: float = RIVER_FLOW_MAX_PX_PER_SEC * clampf(flow_speed, 0.0, 1.0) * current_factor(p, depth)
	return Vector2(flow.x / len * speed * dt, flow.y / len * speed * dt)


## WaterPosture::wade_submerge_px (swim.rs:162-170): 0 unless wading, else 1..10.
static func wade_submerge_px(p: int, depth: float) -> int:
	if not is_wading_posture(p):
		return 0
	var t: float = clampf(depth / SWIM_DEPTH, 0.0, 1.0)
	return int(clampf(round(t * MAX_WADE_SUBMERGE_PX), 1.0, MAX_WADE_SUBMERGE_PX))


## WaterPosture::submerge_px (swim.rs:175-180): 0 dry, 1..10 wading, 11 floating.
static func submerge_px(p: int, depth: float) -> int:
	if p == SWIM:
		return FLOAT_SUBMERGE_PX
	return wade_submerge_px(p, depth)


## swim::depth_water_tint (swim.rs:230-242): water colour of the depth band.
static func depth_water_tint(depth: float) -> Color:
	if depth >= 0.74:
		return COLOR_ABYSS
	elif depth >= 0.54:
		return COLOR_DEEP
	elif depth >= 0.34:
		return COLOR_MID
	elif depth >= 0.16:
		return COLOR_SHALLOW
	return COLOR_SHOAL


## PlayerShadow contact-shadow level by visual lift (runtime.rs:2858-2864).
static func shadow_level(lift: float) -> int:
	if lift > 7.5:
		return 2
	elif lift > 2.5:
		return 1
	return 0


## Dir8::from_vec (src/player_art.rs:254-271). Returns -1 for zero/tiny/non-finite input.
static func dir8_from_vec(x: float, y: float) -> int:
	if not is_finite(x) or not is_finite(y) or x * x + y * y < 1.0e-6:
		return -1
	# Sector 0 points Right; sectors run clockwise on screen (y down).
	const SECTORS: Array = [DIR_RIGHT, DIR_DOWN_RIGHT, DIR_DOWN, DIR_DOWN_LEFT, DIR_LEFT, DIR_UP_LEFT, DIR_UP, DIR_UP_RIGHT]
	var k: int = int(round(atan2(y, x) / (PI / 4.0)))
	return int(SECTORS[posmod(k, 8)])


## Dir8::is_back — Up / UpLeft / UpRight hide the eyes (idle blink/glance skipped).
static func dir8_is_back(d: int) -> bool:
	return d == DIR_UP or d == DIR_UP_LEFT or d == DIR_UP_RIGHT


static func dir8_name(d: int) -> String:
	return str(DIR_NAMES[clampi(d, 0, 7)])


## enter_fall parameters (runtime.rs:1999-2004): duration from tiers, sine-arc height.
static func fall_params(drop_px: float) -> Dictionary:
	var px: float = maxf(drop_px, 0.0)
	var tiers: float = px / TIER_PX
	return {
		"duration": clampf(FALL_DURATION_BASE + tiers * FALL_DURATION_PER_TIER, FALL_DURATION_MIN, FALL_DURATION_MAX),
		"arc_h": minf(FALL_ARC_BASE + px * FALL_ARC_PER_PX, FALL_ARC_MAX),
	}


## slope_factor_target (locomotion.rs:134-146).
static func slope_factor_target(gradient: Vector2, dir: Vector2) -> float:
	return Locomotion.slope_factor_target(gradient, dir)


## stride_distance (locomotion.rs:151-169).
static func stride_distance(ground_delta: Vector2, dz: float) -> float:
	return Locomotion.stride_distance(ground_delta, dz)


## steer_candidates (locomotion.rs:91-129).
static func steer_candidates(delta: Vector2) -> Array:
	return Locomotion.steer_candidates(delta)


## Atlas cell region for clip index / Dir8 / frame: row = clip*8 + dir, col = frame
## (wraps modulo the clip's frame count); cell 20x32. Matches player_art.frame_region().
static func atlas_region(clip: int, dir: int, frame: int) -> Rect2:
	var c: int = clampi(clip, 0, CLIP_COUNT - 1)
	var frames: int = int(ANIM_FRAMES[c])
	var f: int = posmod(frame, maxi(frames, 1))
	var row: int = c * 8 + clampi(dir, 0, 7)
	return Rect2(float(f * CELL_W), float(row * CELL_H), float(CELL_W), float(CELL_H))


static func clip_frame_count(clip: int) -> int:
	return int(ANIM_FRAMES[clampi(clip, 0, CLIP_COUNT - 1)])


static func _as_vec2(v) -> Vector2:
	if v is Vector2:
		return v
	if v is Vector3:
		return Vector2(v.x, v.y)
	if v is Array and v.size() >= 2:
		return Vector2(float(v[0]), float(v[1]))
	if v is Dictionary and v.has("x") and v.has("y"):
		return Vector2(float(v["x"]), float(v["y"]))
	return Vector2.ZERO


## Normalises a core `move_explorer()` result to {"pos": Vector2, "drop": null | {"from",
## "landing"}}. Accepts {"x","y","drop"} (drop: null, {"from", "landing"} or a bare landing
## point) and {"pos", "drop"}.
static func normalize_outcome(raw, from: Vector2) -> Dictionary:
	if not (raw is Dictionary):
		return {"pos": from, "drop": null}
	var d: Dictionary = raw
	var p: Vector2 = from
	if d.has("x") and d.has("y"):
		p = Vector2(float(d["x"]), float(d["y"]))
	elif d.has("pos"):
		p = _as_vec2(d["pos"])
	var drop = null
	var rd = d.get("drop", null)
	if rd is bool:
		# WorldCore shape: drop: bool + flat drop_from_*/drop_* fields.
		if rd and d.has("drop_x") and d.has("drop_y"):
			var from_b: Vector2 = Vector2(float(d.get("drop_from_x", from.x)), float(d.get("drop_from_y", from.y)))
			drop = {"from": from_b, "landing": Vector2(float(d["drop_x"]), float(d["drop_y"]))}
	elif rd is Dictionary:
		var landing_v = null
		if rd.has("landing"):
			landing_v = rd["landing"]
		elif rd.has("pos"):
			landing_v = rd["pos"]
		if landing_v != null:
			var from_v = rd.get("from", from)
			drop = {"from": _as_vec2(from_v), "landing": _as_vec2(landing_v)}
	elif rd is Vector2 or rd is Vector3 or rd is Array:
		drop = {"from": from, "landing": _as_vec2(rd)}
	return {"pos": p, "drop": drop}


# ======================================================================================
# Core queries (duck-typed, guarded)
# ======================================================================================
func _core():
	return water_core if water_core != null else _flat_core


func _height(core, x: float, y: float) -> float:
	if core != null and core.has_method("height_at"):
		var h = core.height_at(x, y)
		if h != null and is_finite(float(h)):
			return float(h)
	return 0.0


func _gradient_at(core, x: float, y: float) -> Vector2:
	if core != null and core.has_method("gradient_at"):
		var g = core.gradient_at(x, y)
		if g is Vector2 and is_finite(g.x) and is_finite(g.y):
			return g
		if g is Array and g.size() >= 2:
			return Vector2(float(g[0]), float(g[1]))
	return Vector2((_height(core, x + 0.25, y) - _height(core, x - 0.25, y)) / 0.5,
		(_height(core, x, y + 0.25) - _height(core, x, y - 0.25)) / 0.5)


## Normalized water depth at a world point; `-1` (unimplemented) or a missing method = dry.
func _water_depth_at(core, x: float, y: float) -> float:
	if core != null and core.has_method("water_depth_at"):
		var d = core.water_depth_at(x, y)
		if d != null:
			var f: float = float(d)
			if not is_finite(f) or f < 0.0:
				return 0.0
			return clampf(f, 0.0, 1.0)
	return 0.0


## Optional local water flow (fx, fy, speed) for swim::current_push; zero when absent.
func _water_flow_at(core, x: float, y: float) -> Vector3:
	if core != null and core.has_method("water_flow_at"):
		var f = core.water_flow_at(x, y)
		if f is Vector3:
			return f
		if f is Dictionary:
			return Vector3(float(f.get("fx", 0.0)), float(f.get("fy", 0.0)), float(f.get("speed", 0.0)))
		if f is Array and f.size() >= 3:
			return Vector3(float(f[0]), float(f[1]), float(f[2]))
	return Vector3.ZERO


func _biome_at(core, x: float, y: float) -> int:
	if core != null and core.has_method("biome_at"):
		return int(core.biome_at(x, y))
	return 0


## Optional prop-footprint veto hook (`solid_blocked(x0, y0, x1, y1) -> bool`), else false.
func _solid_blocked(core, from: Vector2, to: Vector2) -> bool:
	if core != null and core.has_method("solid_blocked"):
		return bool(core.solid_blocked(from.x, from.y, to.x, to.y))
	return false


# ======================================================================================
# Traversal (advance_explorer_smooth + fallback walker glue)
# ======================================================================================

## One core movement query `from + (dx, dy)` (crate advance_explorer semantics).
## Returns {"pos": Vector2, "drop": null | {"from", "landing"}}.
func _advance(core, from: Vector2, dx: float, dy: float) -> Dictionary:
	if core != null and core.has_method("move_explorer"):
		# Always ask for crate semantics (drops reported); the allow_fall filter lives in
		# _advance_smooth exactly like runtime.rs does around advance_explorer().
		var raw = core.move_explorer(from.x, from.y, dx, dy, {"allow_fall": true})
		return normalize_outcome(raw, from)
	return _fallback.advance(core, from, dx, dy)


func _consider(core, from: Vector2, outcome: Dictionary, ref_dir: Vector2, length: float, penalty: float, has_best: bool, best_score: float, best: Dictionary) -> Dictionary:
	if outcome["drop"] != null:
		return {"has_best": has_best, "best_score": best_score, "best": best}
	if _solid_blocked(core, from, outcome["pos"]):
		return {"has_best": has_best, "best_score": best_score, "best": best}
	var moved: Vector2 = outcome["pos"] - from
	var score: float = moved.dot(ref_dir) / length - penalty
	if (not has_best) or score > best_score + 1.0e-4:
		return {"has_best": true, "best_score": score, "best": outcome}
	return {"has_best": has_best, "best_score": best_score, "best": best}


## Port of `advance_explorer_smooth` (runtime.rs:2067-2158): direct x-then-y step first
## (its drop is authoritative when `allow_fall`), then the alternate y-then-x order, then
## the steering fan around `steer_dir` (the held input direction) at the same step length.
## Only non-drop, prop-clear outcomes are scored (`progress - angle_penalty`).
func _advance_smooth(core, from: Vector2, delta: Vector2, steer_dir: Vector2, allow_fall: bool) -> Dictionary:
	var length: float = delta.length()
	if not is_finite(length) or length <= 1.0e-6:
		return {"pos": from, "drop": null}
	var ref_dir: Vector2 = delta / length
	if is_finite(steer_dir.x) and is_finite(steer_dir.y) and steer_dir.length_squared() > 1.0e-8:
		ref_dir = steer_dir.normalized()
	var has_best: bool = false
	var best_score: float = 0.0
	var best: Dictionary = {"pos": from, "drop": null}

	# 1. Direct momentum step, x-then-y: a clear drop is authoritative.
	var direct: Dictionary = _advance(core, from, delta.x, delta.y)
	if direct["drop"] != null:
		var drop_d: Dictionary = direct["drop"]
		if allow_fall and not _solid_blocked(core, from, drop_d["landing"]):
			return direct
	elif not _solid_blocked(core, from, direct["pos"]):
		var moved: Vector2 = direct["pos"] - from
		if moved.length() >= length * Locomotion.STEER_DIRECT_ACCEPT:
			return direct
		has_best = true
		best_score = moved.dot(ref_dir) / length
		best = direct

	# 2. Alternate y-then-x order for the actual step; drops are never allowed here.
	if absf(delta.x) > 1.0e-6 and absf(delta.y) > 1.0e-6:
		var first: Dictionary = _advance(core, from, 0.0, delta.y)
		if first["drop"] == null:
			var second: Dictionary = _advance(core, first["pos"], delta.x, 0.0)
			var r: Dictionary = _consider(core, from, second, ref_dir, length, 0.0, has_best, best_score, best)
			has_best = r["has_best"]
			best_score = r["best_score"]
			best = r["best"]

	# 3. Steering fan around ref_dir at the same step length; every candidate is tried in
	# both axis orders, drops are never selected.
	for cand in Locomotion.steer_candidates(ref_dir * length):
		var step: Vector2 = cand["step"]
		if step.length_squared() <= 1.0e-12:
			continue
		var pen: float = float(cand["penalty"])
		var c1: Dictionary = _advance(core, from, step.x, step.y)
		var r1: Dictionary = _consider(core, from, c1, ref_dir, length, pen, has_best, best_score, best)
		has_best = r1["has_best"]
		best_score = r1["best_score"]
		best = r1["best"]
		if absf(step.x) > 1.0e-6 and absf(step.y) > 1.0e-6:
			var y_first: Dictionary = _advance(core, from, 0.0, step.y)
			if y_first["drop"] == null:
				var c2: Dictionary = _advance(core, y_first["pos"], step.x, 0.0)
				var r2: Dictionary = _consider(core, from, c2, ref_dir, length, pen, has_best, best_score, best)
				has_best = r2["has_best"]
				best_score = r2["best_score"]
				best = r2["best"]

	return best if has_best else {"pos": from, "drop": null}


## high_wall_or_cliff_nearby (runtime.rs:1981-1994): 8 angles x 2 radii, any height
## differing from the feet by more than HOP_CLIFF_CLEARANCE_PX refuses the hop.
func _high_wall_or_cliff_nearby(core, p: Vector2) -> bool:
	var z0: float = _height(core, p.x, p.y)
	for i in range(8):
		var ang: float = float(i) * TAU / 8.0
		var dx: float = cos(ang)
		var dy: float = sin(ang)
		for r in [HOP_CLIFF_PROBE_PX * 0.55, HOP_CLIFF_PROBE_PX]:
			var hz: float = _height(core, p.x + dx * float(r), p.y + dy * float(r))
			if absf(hz - z0) > HOP_CLIFF_CLEARANCE_PX:
				return true
	return false


## enter_fall (runtime.rs:1998-2017): start the scripted cliff drop, clear residual state.
func _enter_fall(core, drop: Dictionary) -> void:
	var from_v: Vector2 = _as_vec2(drop.get("from", pos))
	var landing_v: Vector2 = _as_vec2(drop.get("landing", pos))
	var drop_px: float = maxf(0.0, _height(core, from_v.x, from_v.y) - _height(core, landing_v.x, landing_v.y))
	var p: Dictionary = fall_params(drop_px)
	pos = landing_v
	fall = {"from": from_v, "landing": landing_v, "t": 0.0, "duration": p["duration"], "arc_h": p["arc_h"]}
	locomotion.stop()
	jump_z = 0.0
	jump_vel = 0.0
	moving = false


# ======================================================================================
# step() — port of move_explorer (runtime.rs:2160-2629)
# ======================================================================================

## Advances the explorer by one tick and returns `frame_out()`.
## `delta`: seconds (clamped to 0.033 s like `move_explorer`). `input`: see class docs.
## `core`: world core; defaults to `water_core`, else dry flat ground.
func step(delta: float, input: Dictionary = {}, core = null) -> Dictionary:
	if core == null:
		core = _core()
	if body == null:
		_ensure_visuals()
	var dt: float = clampf(delta, 0.0, DT_CLAMP)
	if not is_finite(dt) or dt <= 0.0:
		return frame_out()

	var landed = null
	var cliff_landed: bool = false

	# --- Active cliff fall: no steering until the landing animation completes. ----------
	if not fall.is_empty():
		locomotion.stop()
		fall["t"] = float(fall["t"]) + dt
		if float(fall["t"]) >= float(fall["duration"]):
			var fall_from: Vector2 = fall["from"]
			var fall_landing: Vector2 = fall["landing"]
			var drop_px: float = maxf(0.0, _height(core, fall_from.x, fall_from.y) - _height(core, fall_landing.x, fall_landing.y))
			pos = fall_landing
			fall = {}
			moving = false
			landed = {"impact": clampf(HEAVY_IMPACT_BASE + drop_px * HEAVY_IMPACT_PER_PX, HEAVY_IMPACT_BASE, HEAVY_IMPACT_MAX), "heavy": true}
			cliff_landed = true
		else:
			moving = false
			last_events = anim.update(dt, {
				"facing": facing, "moving": false, "sprinting": false, "dir": Vector2.ZERO,
				"moved": 0.0, "intended": 0.0, "jump_started": false, "jump_vel": 0.0,
				"cliff_falling": true, "landed": null, "swimming": false,
			})
			last_fx_events = []
			_update_visuals(core)
			return frame_out()

	var pos_before: Vector2 = pos

	# --- Water under the feet before this frame's move. ----------------------------------
	var start_depth: float = _water_depth_at(core, pos.x, pos.y)
	var start_flow: Vector3 = _water_flow_at(core, pos.x, pos.y)
	var start_posture: int = posture_from_depth(start_depth)
	var airborne_at_start: bool = jump_z > 0.0 or jump_vel > 0.0 or cliff_landed
	var grounded_posture: int = DRY if airborne_at_start else start_posture
	var grounded_depth: float = 0.0 if airborne_at_start else start_depth

	# --- Input (locked = a prompt owns the keyboard: no steering, hopping or drift). ----
	var locked: bool = bool(input.get("locked", false))
	var dir := Vector2.ZERO
	if not locked and not cliff_landed:
		if bool(input.get("left", false)):
			dir.x -= 1.0
		if bool(input.get("right", false)):
			dir.x += 1.0
		if bool(input.get("up", false)):
			dir.y -= 1.0
		if bool(input.get("down", false)):
			dir.y += 1.0
		var extra = input.get("dir", null)
		if extra is Vector2:
			dir += extra
	var just_pressed_space: bool = (not locked) and bool(input.get("jump", false))
	var sprint_held: bool = (not locked) and bool(input.get("sprint", false))
	var jump_started: bool = false

	# --- Manual Space hop (cosmetic): wall/cliff clearance + depth rules. ----------------
	var hop_blocked_by_wall: bool = _high_wall_or_cliff_nearby(core, pos)
	if not cliff_landed and just_pressed_space and jump_z <= 0.0 and jump_vel <= 0.0 \
			and not hop_blocked_by_wall and can_hop(grounded_posture):
		jump_vel = hop_velocity(JUMP_VEL, grounded_depth)
		jump_started = true
	if jump_z > 0.0 or jump_vel > 0.0:
		jump_z += jump_vel * dt
		jump_vel -= GRAVITY * dt
		if jump_z <= 0.0:
			var impact_v: float = absf(jump_vel)
			jump_z = 0.0
			jump_vel = 0.0
			if not jump_started:
				landed = {"impact": clampf(HOP_IMPACT_BASE + HOP_IMPACT_SCALE * (impact_v / JUMP_VEL), HOP_IMPACT_MIN, HOP_IMPACT_MAX), "heavy": false}

	# --- Facing (8-dir sector of the input direction), sprint intent, ground speed. ------
	var dir_n := Vector2.ZERO
	if dir.length_squared() > 0.0:
		dir_n = dir.normalized()
	var new_facing: int = dir8_from_vec(dir_n.x, dir_n.y)
	if new_facing >= 0:
		facing = new_facing
	var sprint_intent: bool = sprint_held and dir_n != Vector2.ZERO
	var grounded: bool = not airborne_at_start

	# Depth-scaled ground speed: dry 1.0 -> ankle 0.86 -> knee 0.72 -> waist 0.66..0.55 ->
	# swim 0.68 (Shift = fast swim). Airborne hops keep full land speed.
	var speed: float = SPRINT_SPEED if sprint_intent else WALK_SPEED
	if is_in_water(grounded_posture):
		speed *= speed_multiplier(grounded_posture, grounded_depth)

	# River / estuary current: only while grounded in flowing water (optional core hook).
	var drift := Vector2.ZERO
	if start_flow.z > 0.05 and not airborne_at_start and not locked:
		drift = current_push(grounded_posture, grounded_depth, Vector2(start_flow.x, start_flow.y), start_flow.z, dt)

	# While the seed prompt is open, typing owns the keyboard: stop all momentum at once.
	if locked:
		locomotion.stop()

	var intended: float = 0.0
	var moved: float = 0.0
	var ground_delta := Vector2.ZERO
	if not cliff_landed:
		var z_before: float = _height(core, pos_before.x, pos_before.y)
		# Smoothed input-driven velocity. No input brakes residual momentum.
		var gradient := Vector2.ZERO
		if grounded and dir_n != Vector2.ZERO:
			gradient = _gradient_at(core, pos.x, pos.y)
		var walk_step: Vector2 = locomotion.integrate(dt, dir_n, speed, gradient, grounded)
		intended = speed * dt if dir_n != Vector2.ZERO else 0.0
		var started_fall: bool = false
		# A Space hop must never carry the explorer off a ledge.
		var can_fall: bool = jump_z <= 0.0 and jump_vel <= 0.0 and not jump_started

		# Phase 1: input-driven movement with rough-contour steering.
		if walk_step.length_squared() > 1.0e-12:
			var outcome: Dictionary = _advance_smooth(core, pos, walk_step, dir_n, can_fall)
			if outcome["drop"] != null:
				_enter_fall(core, outcome["drop"])
				jump_started = false
				landed = null
				started_fall = true
			else:
				var walk_actual: Vector2 = outcome["pos"] - pos
				pos = outcome["pos"]
				locomotion.confirm_walk(dt, walk_actual)
		else:
			locomotion.confirm_walk(dt, Vector2.ZERO)

		# Phase 2: river current, applied separately so drift never accumulates in velocity.
		if not started_fall and drift != Vector2.ZERO:
			var outcome2: Dictionary = _advance(core, pos, drift.x, drift.y)
			var dest: Vector2 = pos
			if outcome2["drop"] != null:
				dest = outcome2["drop"]["landing"]
			else:
				dest = outcome2["pos"]
			if not _solid_blocked(core, pos, dest):
				if outcome2["drop"] != null:
					if can_fall:
						_enter_fall(core, outcome2["drop"])
						jump_started = false
						landed = null
						started_fall = true
				else:
					pos = outcome2["pos"]

		if not started_fall and fall.is_empty():
			ground_delta = pos - pos_before
			var z_after: float = _height(core, pos.x, pos.y)
			moving = ground_delta.length() > 0.001
			# Procedural stride: climbs burn more stride per ground pixel.
			moved = stride_distance(ground_delta, z_after - z_before)
		else:
			moving = false
			moved = 0.0
	else:
		moving = false

	# --- Water under the NEW position (reuse the start sample when the explorer did not move).
	var end_depth: float = start_depth
	var end_posture: int = start_posture
	if pos.x != pos_before.x or pos.y != pos_before.y:
		end_depth = _water_depth_at(core, pos.x, pos.y)
		end_posture = posture_from_depth(end_depth)
	var cliff_falling: bool = not fall.is_empty()
	var airborne: bool = cliff_falling or jump_z > 0.0 or jump_vel > 0.0 or jump_started
	# The swim state only owns the body while grounded in deep water.
	var swimming_now: bool = is_swimming_posture(end_posture) and not airborne
	var wading_now: bool = is_wading_posture(end_posture) and not airborne
	water_depth = end_depth if is_in_water(end_posture) else 0.0
	posture = end_posture
	swimming = swimming_now
	wading = wading_now

	# Landing in deep water goes straight into the swim state: no dry squash / landing.
	if swimming and landed != null:
		landed = null

	# Walk <-> Run follows actual input-driven speed with hysteresis.
	var walk_speed: float = locomotion.speed()
	running_gait = locomotion.update_gait(walk_speed, sprint_intent)

	# FX direction follows the actual displacement when gliding/steering; skids/bumps keep
	# the intended input direction.
	var move_dir := dir_n
	if ground_delta.length_squared() > 1.0e-8:
		move_dir = ground_delta.normalized()

	# The landing frame belongs to the squash pose; movement resumes next frame.
	var anim_moving: bool = moving and landed == null and not cliff_falling
	var anim_input := {
		"facing": facing,
		"moving": anim_moving,
		"sprinting": running_gait and anim_moving and not swimming,
		"dir": dir_n,
		"moved": moved,
		"intended": intended,
		"jump_started": jump_started,
		"jump_vel": jump_vel,
		"cliff_falling": cliff_falling,
		"landed": landed,
		"swimming": swimming,
	}
	last_events = anim.update(dt, anim_input)
	_emit_step_events(core, start_posture, end_posture, move_dir, dir_n, sprint_intent)
	_update_visuals(core)
	return frame_out()


## FX/event emission mirroring the two branches at runtime.rs:2502-2628.
func _emit_step_events(core, start_posture: int, end_posture: int, move_dir: Vector2, dir_n: Vector2, sprint_intent: bool) -> void:
	last_fx_events = []
	var events: Dictionary = last_events
	# Animator timing events (renderer / FX may consume these directly too).
	for kind in ["skid", "bump", "takeoff", "apex"]:
		if bool(events.get(kind, false)):
			anim_event.emit(kind, {})
	if events.get("footstep", null) != null:
		anim_event.emit("footstep", events["footstep"])
	if events.get("landed", null) != null:
		anim_event.emit("landed", events["landed"])
	if int(events.get("swim_stroke", -1)) >= 0:
		anim_event.emit("swim_stroke", {"side": int(events["swim_stroke"])})

	var gz: float = _height(core, pos.x, pos.y)
	var ground_y: float = pos.y - gz
	var theme: int = _biome_at(core, pos.x, pos.y)
	var dry_fx: bool = (not is_in_water(end_posture)) and (not is_in_water(start_posture))
	if dry_fx:
		if bool(events["takeoff"]):
			_push_fx("takeoff", {"x": pos.x, "y": ground_y, "dir": move_dir, "theme": theme})
		if bool(events["apex"]):
			_push_fx("apex", {"x": pos.x, "y": ground_y - jump_z, "theme": theme})
		if bool(events["skid"]):
			_push_fx("skid", {"x": pos.x, "y": ground_y, "dir": dir_n, "theme": theme})
		if bool(events["bump"]):
			_push_fx("bump", {"x": pos.x, "y": ground_y, "dir": dir_n, "theme": theme})
		if events["footstep"] != null:
			var s: Dictionary = events["footstep"]
			_push_fx("footstep", {"x": pos.x, "y": ground_y, "dir": move_dir, "theme": theme, "run": bool(s["run"]), "side": int(s["side"])})
		if events["landed"] != null:
			var l: Dictionary = events["landed"]
			_push_fx("land", {"x": pos.x, "y": ground_y, "theme": theme, "impact": float(l["impact"]), "heavy": bool(l["heavy"])})
	else:
		# In water: crossing the waterline / landing seeds a splash; wading footsteps seed
		# ripples; swim strokes add a catch event. Continuous wake is the water overlay's job.
		var crossed_into_water: bool = (not is_in_water(start_posture)) and is_in_water(end_posture)
		if crossed_into_water or events["landed"] != null:
			_push_fx("water_step", {"x": pos.x, "y": ground_y, "dir": move_dir, "depth": water_depth, "run": true, "side": 0, "theme": theme})
		if events["footstep"] != null:
			var s2: Dictionary = events["footstep"]
			_push_fx("water_step", {"x": pos.x, "y": ground_y, "dir": move_dir, "depth": water_depth, "run": bool(s2["run"]), "side": int(s2["side"]), "theme": theme})
		if int(events["swim_stroke"]) >= 0:
			_push_fx("water_stroke", {"x": pos.x, "y": ground_y, "dir": move_dir, "side": int(events["swim_stroke"]), "sprint": sprint_intent, "theme": theme})


func _push_fx(kind: String, data: Dictionary) -> void:
	last_fx_events.append({"kind": kind, "data": data})
	fx_event.emit(kind, data)


# ======================================================================================
# Per-frame outputs
# ======================================================================================

## Ground-plane position `(x, y)` and visual lift (px above the ground) for drawing.
## During a cliff fall the from -> landing path is interpolated with a smoothstep and a
## sine arc (Explorer::ground_pose, runtime.rs:219-231).
func ground_pose() -> Vector3:
	if not fall.is_empty():
		var t: float = clampf(float(fall["t"]) / maxf(float(fall["duration"]), 0.001), 0.0, 1.0)
		var e: float = t * t * (3.0 - 2.0 * t)
		var a: Vector2 = fall["from"]
		var b: Vector2 = fall["landing"]
		var p: Vector2 = a + (b - a) * e
		var lift: float = sin(PI * t) * float(fall["arc_h"])
		return Vector3(p.x, p.y, lift)
	return Vector3(pos.x, pos.y, jump_z)


## Camera follow target = projected ground contact of the RENDERED pose, `(gx, gy - gz)`.
## Uses ground_pose() (interpolated during a cliff fall) and deliberately ignores the
## cosmetic lift (hop / fall arc), exactly like follow_camera (runtime.rs:2638-2646).
func camera_target(core = null) -> Vector2:
	var c = core if core != null else _core()
	var gp: Vector3 = ground_pose()
	var gz: float = _height(c, gp.x, gp.y)
	return Vector2(gp.x, gp.y - gz)


func clip() -> int:
	return anim.clip


func clip_name() -> String:
	return str(CLIP_NAMES[anim.clip])


func frame_index() -> int:
	return anim.frame


## Current atlas cell region (manifest-driven when available, else the baked table).
func frame_region_rect(clip_id: int, dir: int, frame_idx: int) -> Rect2:
	if not _manifest.is_empty():
		var r: Rect2 = PlayerArt.frame_region(_manifest, str(CLIP_NAMES[clampi(clip_id, 0, CLIP_COUNT - 1)]), dir, frame_idx)
		if r.size.x > 0.0:
			return r
	return atlas_region(clip_id, dir, frame_idx)


## True when the pack atlas (manifest + atlas.png) loaded; the child sprites only draw then.
func atlas_ready() -> bool:
	return _atlas_ready


## Returns the cached per-frame output dictionary (a fresh shallow copy).
## Keys: pos, ground_pose (Vector3 x,y,lift), screen_feet (snapped sprite x,y),
## ground_feet (snapped sprite x, shadow row), clip, clip_name, frame, facing, facing_name,
## wade_rows, posture, posture_name, water_depth, wading, swimming, moving, airborne,
## cliff_falling, fall, jump_z, jump_vel, lift, speed, running_gait, shadow_level, tint
## (submerged-silhouette colour, alpha 150/255), theme, camera_snapped.
func frame_out() -> Dictionary:
	if _frame.is_empty():
		_update_visuals(_core())
	return _frame.duplicate()


## Mirror of `FollowState`/`Sync`: recompute snapped positions + child sprites. Call after
## changing `camera_snapped` (the main scene sets it from `WorldCamera.snapped` each frame).
func sync_visuals(camera_override = null) -> void:
	if camera_override is Vector2:
		camera_snapped = camera_override
	_update_visuals(_core())


func _wade_rows() -> int:
	if (wading or swimming) and fall.is_empty() and jump_z <= 0.0:
		return submerge_px(posture, water_depth)
	return 0


func _is_airborne_now() -> bool:
	return (not fall.is_empty()) or jump_z > 0.0 or jump_vel > 0.0


func _compute_frame(core) -> Dictionary:
	var gp: Vector3 = ground_pose()
	var gz: float = _height(core, gp.x, gp.y)
	var ground_screen_y: float = gp.y - gz
	var lift: float = gp.z
	var sprite_screen_y: float = ground_screen_y - lift
	var cam: Vector2 = camera_snapped
	var sprite_x: float = cam.x + round(gp.x - cam.x)
	var sprite_y: float = cam.y + round(sprite_screen_y - cam.y)
	var shadow_y: float = cam.y + round(ground_screen_y - cam.y)
	var wade_rows: int = _wade_rows()
	var pose: Vector2i = anim.current()
	var tint: Color = depth_water_tint(water_depth)
	_frame = {
		"pos": pos,
		"ground_pose": gp,
		"screen_feet": Vector2(sprite_x, sprite_y),
		"ground_feet": Vector2(sprite_x, shadow_y),
		"clip": pose.x,
		"clip_name": str(CLIP_NAMES[pose.x]),
		"frame": pose.y,
		"facing": facing,
		"facing_name": dir8_name(facing),
		"wade_rows": wade_rows,
		"posture": posture,
		"posture_name": posture_name(posture),
		"water_depth": water_depth,
		"wading": wading,
		"swimming": swimming,
		"moving": moving,
		"airborne": _is_airborne_now(),
		"cliff_falling": not fall.is_empty(),
		"fall": not fall.is_empty(),
		"jump_z": jump_z,
		"jump_vel": jump_vel,
		"lift": lift,
		"speed": locomotion.speed(),
		"running_gait": running_gait,
		"shadow_level": shadow_level(lift),
		"tint": Color(tint.r, tint.g, tint.b, float(SUBMERGED_ALPHA) / 255.0),
		"theme": _biome_at(core, gp.x, gp.y),
		"camera_snapped": cam,
	}
	return _frame


func _update_visuals(core) -> void:
	if body == null:
		_ensure_visuals()
	var f: Dictionary = _compute_frame(core)
	if body == null:
		return
	var wade_rows: int = int(f["wade_rows"])
	var feet: Vector2 = f["screen_feet"]
	var ground_feet: Vector2 = f["ground_feet"]
	var reg: Rect2 = frame_region_rect(int(f["clip"]), facing, int(f["frame"]))
	# Layout is always computed (so frame_out()/tests see it without the atlas); the
	# sprites only draw once the pack atlas loaded (`_atlas_ready`).
	# The node itself sits on the snapped projected feet (SCREEN-SPACE position); children
	# are offsets from there. This makes the node usable as a Godot Y-sort key (props and
	# the player in one y-sorted parent) exactly like Bevy's `(sprite_y - cam_y)` depth.
	position = feet
	# Main cell: rows 0..(32 - wade_rows), bottom-centre pinned at the feet row (Bevy's
	# BOTTOM_CENTER anchor on the cropped rect): the body sinks by wade_rows pixels.
	body.region_rect = Rect2(reg.position.x, reg.position.y, float(CELL_W), float(CELL_H - wade_rows))
	body.position = Vector2(-float(CELL_W) * 0.5, -float(CELL_H - wade_rows))
	body.visible = _atlas_ready
	if wade_rows > 0:
		# Submerged slice: the hidden bottom rows, anchored TOP_CENTER 1 px below the feet
		# row, tinted with the depth-band water colour at alpha 150 (runtime.rs:2825-2852).
		submerged.region_rect = Rect2(reg.position.x, reg.position.y + float(CELL_H - wade_rows), float(CELL_W), float(wade_rows))
		submerged.position = Vector2(-float(CELL_W) * 0.5, 1.0)
		var t: Color = depth_water_tint(water_depth)
		submerged.modulate = Color8(t.r8, t.g8, t.b8, SUBMERGED_ALPHA)
		submerged.visible = _atlas_ready
	else:
		submerged.visible = false
	# Contact shadow: Bevy's world sync_visuals keeps the circular contact-shadow sprite
	# hidden (the directional cast shadow lives in the shadow overlay); opt-in here.
	# It stays on the ground row (feet row + lift difference) regardless of the hop/fall
	# lift, centred at (feet.x, ground row + 1).
	var lvl: int = int(f["shadow_level"])
	if shadow != null:
		if _shadow_textures.size() > lvl:
			shadow.texture = _shadow_textures[lvl]
		shadow.position = Vector2(0.0, (ground_feet.y - feet.y) + 1.0)
		shadow.visible = show_contact_shadow and not swimming


func _ensure_visuals() -> void:
	if body != null:
		return
	shadow = Sprite2D.new()
	shadow.name = "Shadow"
	shadow.centered = true
	shadow.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	shadow.visible = false
	add_child(shadow)
	submerged = Sprite2D.new()
	submerged.name = "Submerged"
	submerged.centered = false
	submerged.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	submerged.visible = false
	add_child(submerged)
	body = Sprite2D.new()
	body.name = "Body"
	body.centered = false
	body.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	body.visible = false
	add_child(body)
	_load_atlas()
	_shadow_textures = PlayerArt.shadow_textures()


func _load_atlas() -> void:
	_atlas_ready = false
	_atlas_texture = null
	_manifest = PlayerArt.load_manifest()
	if _manifest.is_empty():
		return
	var tex: ImageTexture = PlayerArt.atlas_texture(_manifest)
	if tex == null:
		return
	_atlas_texture = tex
	body.texture = tex
	submerged.texture = tex
	_atlas_ready = true
