extends Node2D
class_name Player
## Fixed-scene explorer: direct port of `src/player.rs` (movement, wading/swimming, jump,
## procedural 20x28 sprite, contact shadow, CharReflectionUniform outputs).
##
## The Bevy game draws the fixed-scene player by **painting pixels** every frame
## (`draw_character_pixels`, src/player.rs:899-1276) into a 20x28 RGBA image that sits,
## centred, on a nearest-filtered sprite. This script does exactly the same: the static
## `draw_character_pixels()` below is a line-by-line port (verified byte-for-byte against
## the Rust function on 23 poses, see tests/test_player.gd) and `step()` uploads the
## pixels to a child `Sprite2D` every tick.
##
## Coordinates: `pos` is the explorer's FEET position in the 480x270 virtual view
## (x right, y down, float). The node's own `position` is the pixel-snapped feet point
## `(round(pos.x), round(pos.y))`; children are positioned relative to it with the exact
## Bevy snapping rules.
##
## Public API:
##   step(delta, input, water_core)  advance one tick (call at 60 Hz or from tests)
##   char_info() -> Vector4          (view_x, view_y, in_water ? 1 : 0, facing 0..3)
##   char_anim() -> Vector4          (bob_px, walk_phase, jump_z, wade_depth)
##   char_uniforms() -> Dictionary   {"char_info": Vector4, "char_anim": Vector4}
##   shadow_info() -> Vector4        (view_x, view_y, body_height 24, foot_radius 7;
##                                    height/radius 0 while swimming = cast shadow off)
##   bind_core(core), reset(start), auto_step (live Input in _physics_process)
##   sprite_pixels() -> PackedByteArray   RGBA8 20x28 pixels uploaded to the sprite
##   shadow_level(jump_z), water_posture(depth), water_speed_mult(posture, depth),
##   scene_start(scene_kind), depth_water_tint(depth)   [static helpers]
##
## Live mode (`auto_step = true`, the default): `_physics_process` polls physical keys
## W/A/S/D + arrows, Shift (sprint) and Space (jump edge) and steps with `water_core`
## (flat land while it is null). Signals `splash`, `startle`, `trail_step` and
## `afterimage` carry the render-only events the Rust code pushes into the particle
## queues (SplashBurstEvent / FishStartleQueue / movement trails).
##
## `input` dictionary keys (all optional):
##   "left" / "right" / "up" / "down": bool   raw axis intent (WASD / arrows)
##   "dir": Vector2                           extra axis intent added to the bools
##   "sprint": bool                           Shift
##   "jump": bool                             Space *pressed this tick* (edge, not held)
##
## `water_core` is duck-typed. Required: `wading_depth(x, y) -> float`,
## `can_player_enter(x, y) -> bool`. Optional: `inject_disturbance_view(x, y, radius,
## strength)`, `inject_wake_segment(x0, y0, x1, y1, radius, strength)` (sim cells),
## `revision()` + `scene_kind()` (teleports to the scene start on change), and
## `sample_flow_view(x, y)` / `beach_shore_y(x)` / `elapsed()` (river current / beach
## surge push, inactive until the core exposes them).

# --- Fixed-scene constants (src/player.rs:19-27, src/water.rs:63-71, 182-303) ----------
const VIEW_W: int = 480
const VIEW_H: int = 270
const SIM_W: int = 240
const SIM_H: int = 135
const SPRITE_W: int = 20
const SPRITE_H: int = 28
const WALK_SPEED_PX: float = 68.0
const SPRINT_SPEED_PX: float = 104.0
const SWIM_SPEED_MULT: float = 0.68
const Y_STEP_FACTOR: float = 0.72          # step.y = dir.y * speed * 0.72 * dt
const JUMP_VEL: float = 78.0               # jump_vel = if swimming_now { 48.0 } else { 78.0 }
const SWIM_JUMP_VEL: float = 48.0
const GRAVITY_PX: float = 250.0
const DT_MAX: float = 0.05                 # dt = time.delta_secs().min(0.05)
const WALK_PHASE_RATE: float = 9.5
const SPRINT_PHASE_RATE: float = 14.0
const SWIM_PHASE_RATE: float = 6.2
const SWIM_SPRINT_PHASE_RATE: float = 9.8
const SWIM_IDLE_PHASE_RATE: float = 2.1
const MAX_WADE_DEPTH: float = 0.36
const ANKLE_MAX_DEPTH: float = 0.14
const KNEE_MAX_DEPTH: float = 0.25
const PLAYER_SHADOW_BODY_HEIGHT: float = 24.0
const PLAYER_SHADOW_FOOT_RADIUS: float = 7.0
const CLICK_SPLASH_RADIUS: float = 3.8
const CLICK_SPLASH_STRENGTH: float = -2.6
const DRAG_WAKE_RADIUS: float = 2.6
const DRAG_WAKE_STRENGTH: float = -0.98
const IDLE_RIPPLE_START: float = 0.45      # spawn_player idle_ripple_timer
const IDLE_RIPPLE_PERIOD: float = 0.65
const AFTERIMAGE_PERIOD: float = 0.085
const RIVER_FLOW_MAX_PX_PER_SEC: float = 34.0
const BEACH_SURGE_MAX_PX_PER_SEC: float = 18.0
const BEACH_WAVE_SPEED: float = 1.85
const BEACH_WAVE_FREQ: float = 0.31
const BEACH_WAVE_SHOAL_POW: float = 0.82

# Facing (player.rs Facing::as_f32): Down 0, Up 1, Left 2, Right 3.
const FACING_DOWN: int = 0
const FACING_UP: int = 1
const FACING_LEFT: int = 2
const FACING_RIGHT: int = 3

# WaterPosture (src/player.rs:29-51).
enum Posture { DRY, WADE_ANKLE, WADE_KNEE, WADE_WAIST, SWIM }

# Water tint palette by depth band (src/water.rs:318-326).
const COLOR_SHOAL := [148, 240, 220, 255]
const COLOR_SHALLOW := [60, 194, 200, 255]
const COLOR_MID := [27, 138, 184, 255]
const COLOR_DEEP := [20, 80, 144, 255]
const COLOR_ABYSS := [11, 36, 84, 255]
const COLOR_FOAM := [235, 253, 251, 255]

# Shadow art helper (player_art.gd: baked golden shadow frames with a procedural fallback).
const PlayerArt := preload("res://scripts/player_art.gd")

# Particle-side events the Rust code forwards to other plugins (render-only, not simulated
# here). Connect to them from the FX layer; safe to ignore.
signal splash(view_x: float, view_y: float, count: int, speed: float)
signal startle(view_x: float, view_y: float, radius: float)
signal trail_step(foot_pos: Vector2, side: float, in_water: bool, swimming: bool, wading: bool, sprinting: bool)
signal afterimage(view_pos: Vector2, in_water: bool, jump_z: float)

# --- State (PlayerState, src/player.rs:102-123; field names mirror the Rust struct) -----
var pos: Vector2 = Vector2(216.0, 82.0)     # feet, view pixels, float
var prev_pos: Vector2 = Vector2(216.0, 82.0)
var facing: int = FACING_RIGHT
var walk_phase: float = 0.0
var swim_phase: float = 0.0
var idle_ripple_timer: float = IDLE_RIPPLE_START
var step_wake_accum: float = 0.0
var trail_step_accum: float = 0.0
var afterimage_timer: float = 0.0
var step_left: bool = false
var jump_z: float = 0.0
var jump_vel: float = 0.0
var was_in_water: bool = false
var was_swimming: bool = false
var wading: bool = false
var swimming: bool = false
var wade_depth: float = 0.0
var sprinting: bool = false
var in_water: bool = false                  # `in_water_after`; feeds char_info.z
var bob_px: float = 0.0                     # feeds char_anim.x
var elapsed: float = 0.0                    # time.elapsed_secs() (unclamped app clock)
var moved_dist: float = 0.0                 # last step's moved distance (px)
var scene_revision: int = -1                # matched against core.revision() when exposed

## Water simulation core (WaterCore). May be left null: step() then runs on dry flat land
## (walking works, no water depth/queries). Bind a core for wading, swimming and wake.
var water_core = null
## When true, `_physics_process` polls physical keys (WASD/arrows, Shift, Space) and calls
## step(). Tests drive step() directly with auto_step = false.
var auto_step: bool = true

var sprite: Sprite2D = null
var shadow_sprite: Sprite2D = null

var _sprite_tex: ImageTexture = null
var _sprite_img: Image = null
var _sprite_buf: PackedByteArray = PackedByteArray()
var _shadow_textures: Array = []
var _jump_was_down: bool = false
var _flat_core = _FlatCore.new()


class _FlatCore:
	extends RefCounted
	## Dry, unbounded ground: used when step() is called without a water core.

	func wading_depth(_x: float, _y: float) -> float:
		return 0.0

	func can_player_enter(_x: float, _y: float) -> bool:
		return true

	func can_player_stand(_x: float, _y: float) -> bool:
		return true


# ======================================================================================
# Lifecycle
# ======================================================================================

func _ready() -> void:
	if sprite == null:
		_setup_visuals()
	_sync_visuals(true)


func _physics_process(delta: float) -> void:
	if not auto_step:
		return
	step(delta, _live_input(), water_core)


## Binds the water core used by `_physics_process` (and by step() when no explicit core
## is passed). Arms the scene-revision check so the next step teleports to the scene's
## player start when the core exposes `revision()` / `scene_kind()`.
func bind_core(core) -> void:
	water_core = core
	scene_revision = -1


## Resets to the state `spawn_player` creates (src/player.rs:281-303) at `start`
## (default: the Beach start, 216, 82). `elapsed` and `scene_revision` are kept.
func reset(start: Vector2 = Vector2(216.0, 82.0)) -> void:
	pos = start
	prev_pos = start
	facing = FACING_RIGHT
	walk_phase = 0.0
	swim_phase = 0.0
	idle_ripple_timer = IDLE_RIPPLE_START
	step_wake_accum = 0.0
	trail_step_accum = 0.0
	afterimage_timer = 0.0
	step_left = false
	jump_z = 0.0
	jump_vel = 0.0
	was_in_water = false
	was_swimming = false
	wading = false
	swimming = false
	wade_depth = 0.0
	sprinting = false
	in_water = false
	bob_px = 0.0
	moved_dist = 0.0
	_jump_was_down = false
	_sync_visuals(true)


# ======================================================================================
# Live input (standalone play); tests use step() directly
# ======================================================================================

func _live_input() -> Dictionary:
	var left: bool = Input.is_physical_key_pressed(KEY_A) or Input.is_physical_key_pressed(KEY_LEFT)
	var right: bool = Input.is_physical_key_pressed(KEY_D) or Input.is_physical_key_pressed(KEY_RIGHT)
	var up: bool = Input.is_physical_key_pressed(KEY_W) or Input.is_physical_key_pressed(KEY_UP)
	var down: bool = Input.is_physical_key_pressed(KEY_S) or Input.is_physical_key_pressed(KEY_DOWN)
	var sprint: bool = Input.is_physical_key_pressed(KEY_SHIFT)
	var jump_down: bool = Input.is_physical_key_pressed(KEY_SPACE)
	var jump: bool = jump_down and not _jump_was_down
	_jump_was_down = jump_down
	return {"left": left, "right": right, "up": up, "down": down, "sprint": sprint, "jump": jump}


# ======================================================================================
# Player state helpers (static, pure)
# ======================================================================================

## classify_water_posture (src/player.rs:38-51).
static func water_posture(depth: float) -> int:
	if depth <= 0.001:
		return Posture.DRY
	elif depth <= ANKLE_MAX_DEPTH:
		return Posture.WADE_ANKLE
	elif depth <= KNEE_MAX_DEPTH:
		return Posture.WADE_KNEE
	elif depth <= MAX_WADE_DEPTH:
		return Posture.WADE_WAIST
	return Posture.SWIM


## water_speed_mult (src/player.rs:53-65).
static func water_speed_mult(posture: int, depth: float) -> float:
	match posture:
		Posture.DRY:
			return 1.0
		Posture.WADE_ANKLE:
			return 0.86
		Posture.WADE_KNEE:
			return 0.72
		Posture.WADE_WAIST:
			var t: float = clampf((depth - KNEE_MAX_DEPTH) / (MAX_WADE_DEPTH - KNEE_MAX_DEPTH), 0.0, 1.0)
			return 0.66 - 0.11 * t
		Posture.SWIM:
			return SWIM_SPEED_MULT
	return 1.0


## depth_water_tint (src/player.rs:67-80).
static func depth_water_tint(depth: float) -> Array:
	if depth >= 0.74:
		return COLOR_ABYSS
	elif depth >= 0.54:
		return COLOR_DEEP
	elif depth >= 0.34:
		return COLOR_MID
	elif depth >= 0.16:
		return COLOR_SHALLOW
	return COLOR_SHOAL


## player_shadow_level (src/player.rs:163-172).
static func shadow_level(jz: float) -> int:
	if jz > 7.5:
		return 2
	elif jz > 2.5:
		return 1
	return 0


## WaterSceneKind::player_start (src/water.rs:143-151, 182-250).
static func scene_start(scene_kind: int) -> Vector2:
	match scene_kind:
		0:
			return Vector2(72.0, 162.0)     # Cenote
		1:
			return Vector2(112.0, 224.0)    # River
		2:
			return Vector2(216.0, 82.0)     # Beach (startup scene)
		3:
			return Vector2(240.0, 236.0)    # Pond
		4:
			return Vector2(240.0, 246.0)    # Swamp
		5:
			return Vector2(240.0, 208.0)    # Ocean
	return Vector2(216.0, 82.0)


# ======================================================================================
# Simulation step: port of move_and_splash_player (src/player.rs:347-783)
# ======================================================================================

## Advances the player by one tick.
## `delta`: seconds (clamped to 0.05 for physics, like Bevy; `elapsed` uses the raw delta).
## `input`: see the class docs (left/right/up/down, dir, sprint, jump).
## `core`: water core; defaults to `water_core`, else dry flat land.
func step(delta: float, input: Dictionary = {}, core = null) -> void:
	if core == null:
		core = water_core
	if core == null or not core.has_method("wading_depth") or not core.has_method("can_player_enter"):
		core = _flat_core
	_maybe_follow_scene(core)
	var raw_dt: float = maxf(delta, 0.0)
	elapsed += raw_dt
	var dt: float = clampf(raw_dt, 0.0, DT_MAX)

	# --- input direction (WASD / arrows, normalised) ---------------------------------
	var dir := Vector2.ZERO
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
	if dir.length_squared() > 0.0:
		dir = dir.normalized()
		if absf(dir.x) >= absf(dir.y):
			facing = FACING_LEFT if dir.x < 0.0 else FACING_RIGHT
		else:
			facing = FACING_UP if dir.y < 0.0 else FACING_DOWN

	var sprinting_now: bool = bool(input.get("sprint", false))
	sprinting = sprinting_now
	var wade_d: float = float(core.wading_depth(pos.x, pos.y))
	var posture_now: int = water_posture(wade_d)
	var in_water_now: bool = posture_now != Posture.DRY and jump_z <= 0.5
	var swimming_now: bool = posture_now == Posture.SWIM and jump_z <= 0.5

	var speed: float = SPRINT_SPEED_PX if sprinting_now else WALK_SPEED_PX
	if in_water_now:
		speed *= water_speed_mult(posture_now, wade_d)

	prev_pos = pos
	# Bevy: step = Vec2::new(dir.x * speed * dt, dir.y * speed * 0.72 * dt)
	var step_vec := Vector2(dir.x * speed * dt, dir.y * speed * Y_STEP_FACTOR * dt)

	# Optional current push (src/player.rs:425-457). Inactive until WaterCore exposes
	# sample_flow_view (+ beach_shore_y for the beach surge).
	if in_water_now and core.has_method("sample_flow_view") and core.has_method("scene_kind"):
		var kind: int = int(core.scene_kind())
		if kind == 1:  # River
			var flow = _as_vec3(core.sample_flow_view(pos.x, pos.y))
			if flow != null and flow.z > 0.05:
				# Current push grows with water depth: gentle ankle tug -> strong swim drift.
				var push_factor: float = 0.56 if swimming_now else 0.18 + 0.28 * clampf(wade_d / MAX_WADE_DEPTH, 0.0, 1.0)
				var push: float = RIVER_FLOW_MAX_PX_PER_SEC * push_factor * dt
				step_vec.x += flow.x * push
				step_vec.y += flow.y * push * Y_STEP_FACTOR
		elif kind == 2 and core.has_method("beach_shore_y"):  # Beach
			var flow_b = _as_vec3(core.sample_flow_view(pos.x, pos.y))
			if flow_b != null and flow_b.z > 0.18:
				# Rhythmic shoreward surge / backwash locked 1:1 to the shader roller phase.
				var dist_s: float = maxf(pos.y - float(core.beach_shore_y(pos.x)), 0.0)
				var t_elapsed: float = float(core.elapsed()) if core.has_method("elapsed") else elapsed
				var phase: float = t_elapsed * BEACH_WAVE_SPEED + pow(dist_s, BEACH_WAVE_SHOAL_POW) * BEACH_WAVE_FREQ
				var s: float = sin(phase)
				var surge: float = pow(s, 0.85) if s > 0.0 else s * 0.65
				var depth_scale: float = 0.65 if swimming_now else 0.24 + 0.36 * clampf(wade_d / MAX_WADE_DEPTH, 0.0, 1.0)
				var push_b: float = BEACH_SURGE_MAX_PX_PER_SEC * flow_b.z * depth_scale * surge * dt
				step_vec.x += flow_b.x * push_b
				step_vec.y += flow_b.y * push_b * Y_STEP_FACTOR

	# --- axis-separated movement, blocked per axis by can_player_enter ----------------
	var moved: float = 0.0
	if absf(step_vec.x) > 0.0:
		var nx: float = pos.x + step_vec.x
		if bool(core.can_player_enter(nx, pos.y)):
			moved += absf(step_vec.x)
			pos.x = nx
	if absf(step_vec.y) > 0.0:
		var ny: float = pos.y + step_vec.y
		if bool(core.can_player_enter(pos.x, ny)):
			moved += absf(step_vec.y)
			pos.y = ny
	moved_dist = moved

	var move_vec: Vector2 = pos - prev_pos
	var move_dir: Vector2 = move_vec.normalized() if move_vec.length_squared() > 0.001 else Vector2.RIGHT
	var perp := Vector2(-move_dir.y, move_dir.x)

	# --- walk / swim phase ------------------------------------------------------------
	if moved > 0.0:
		walk_phase += dt * (SPRINT_PHASE_RATE if sprinting_now else WALK_PHASE_RATE)
		if swimming_now:
			swim_phase += dt * (SWIM_SPRINT_PHASE_RATE if sprinting_now else SWIM_PHASE_RATE)
	else:
		walk_phase = 0.0
		if swimming_now:
			# Slow gentle treading stroke when idling in deep water.
			swim_phase += dt * SWIM_IDLE_PHASE_RATE

	# --- jump / hop -------------------------------------------------------------------
	if bool(input.get("jump", false)) and jump_z <= 0.01:
		jump_vel = SWIM_JUMP_VEL if swimming_now else JUMP_VEL
	var was_airborne: bool = jump_z > 0.0
	if jump_z > 0.0 or jump_vel > 0.0:
		jump_z += jump_vel * dt
		jump_vel -= GRAVITY_PX * dt
		if jump_z <= 0.0:
			jump_z = 0.0
			jump_vel = 0.0
	var just_landed: bool = was_airborne and jump_z == 0.0

	# --- water state after the move ---------------------------------------------------
	var new_wade_d: float = float(core.wading_depth(pos.x, pos.y))
	var new_posture: int = water_posture(new_wade_d)
	var in_water_after: bool = new_posture != Posture.DRY and jump_z <= 2.0
	swimming = new_posture == Posture.SWIM and jump_z <= 2.0
	wading = in_water_after and not swimming
	wade_depth = new_wade_d if in_water_after else 0.0
	in_water = in_water_after

	# --- wake / ripple / splash emission (src/player.rs:526-621) ----------------------
	if in_water_after:
		if moved > 0.12:
			var wake_rad: float
			if swimming:
				wake_rad = DRAG_WAKE_RADIUS * 1.12
			else:
				wake_rad = DRAG_WAKE_RADIUS * (0.78 + 0.25 * clampf(new_wade_d / MAX_WADE_DEPTH, 0.0, 1.0))
			var wake_str: float
			if swimming:
				wake_str = DRAG_WAKE_STRENGTH * (0.64 if sprinting_now else 0.44)
			elif sprinting_now:
				wake_str = DRAG_WAKE_STRENGTH * 0.48
			else:
				wake_str = DRAG_WAKE_STRENGTH * 0.30
			var trail_start: Vector2 = prev_pos - move_dir * 1.0
			var trail_end: Vector2 = pos - move_dir * 1.0
			var p0: Vector2 = _view_to_sim(trail_start.x, trail_start.y)
			var p1: Vector2 = _view_to_sim(trail_end.x, trail_end.y)
			_inject_wake_segment(core, int(round(p0.x)), int(round(p0.y)), int(round(p1.x)), int(round(p1.y)), wake_rad, wake_str)
		elif swimming:
			# Subtle rhythmic treading ripples when floating in deep water.
			idle_ripple_timer -= dt
			if idle_ripple_timer <= 0.0:
				idle_ripple_timer = IDLE_RIPPLE_PERIOD
				_inject_disturbance(core, pos.x, pos.y - 1.0, CLICK_SPLASH_RADIUS * 0.56, CLICK_SPLASH_STRENGTH * 0.20)

		if not was_in_water:
			_inject_disturbance(core, pos.x, pos.y, CLICK_SPLASH_RADIUS * 0.68, CLICK_SPLASH_STRENGTH * 0.46)
			splash.emit(pos.x, pos.y, 4, 24.0)
		elif swimming and not was_swimming:
			# Buoyant push-off ripple when transitioning from waist-deep wade into swimming.
			_inject_disturbance(core, pos.x, pos.y, CLICK_SPLASH_RADIUS * 0.90, CLICK_SPLASH_STRENGTH * 0.58)
			splash.emit(pos.x, pos.y, 6, 28.0)
		if just_landed:
			_inject_disturbance(core, pos.x, pos.y, CLICK_SPLASH_RADIUS * 1.25, CLICK_SPLASH_STRENGTH * 1.35)
			splash.emit(pos.x, pos.y, 12, 48.0)
			startle.emit(pos.x, pos.y, 78.0)
		step_wake_accum = 0.0
	else:
		step_wake_accum = 0.0

	# --- movement-trail accumulators (src/player.rs:623-762) --------------------------
	# Dust puffs / boot prints / wake foam are spawned by the particle systems in Bevy;
	# here the accumulators and the events they would fire are kept and signalled.
	if moved > 0.0 and jump_z <= 0.5:
		trail_step_accum += moved
		var interval: float = 7.5
		if swimming:
			interval = 3.5 if sprinting_now else 4.8
		elif wading:
			interval = 4.0 if sprinting_now else 5.5
		elif sprinting_now:
			interval = 5.5
		if trail_step_accum >= interval:
			trail_step_accum = 0.0
			step_left = not step_left
			var side_sign: float = -1.0 if step_left else 1.0
			var foot_pos: Vector2 = pos + perp * (side_sign * 2.5) - move_dir * 1.5
			trail_step.emit(foot_pos, side_sign, in_water_after, swimming, wading, sprinting_now)
	else:
		trail_step_accum = 0.0

	# Afterimage timing (sprint / airborne) kept for the trail/FX layer.
	afterimage_timer -= dt
	var show_afterimage: bool = (sprinting_now and moved > 0.25) or jump_z > 1.5
	if show_afterimage and afterimage_timer <= 0.0:
		afterimage_timer = AFTERIMAGE_PERIOD
		afterimage.emit(pos, in_water_after, jump_z)

	was_in_water = in_water_after
	was_swimming = swimming

	# --- bob_px (src/player.rs:767-773) ------------------------------------------------
	if swimming and jump_z == 0.0:
		bob_px = 1.0 if sin(swim_phase) > 0.35 else 0.0
	elif moved > 0.0 and jump_z == 0.0:
		bob_px = round(absf(sin(walk_phase * 2.0)))
	else:
		bob_px = 0.0

	_sync_visuals()


# ======================================================================================
# Uniform outputs
# ======================================================================================

## char_info = (view_x, view_y, in_water ? 1 : 0, facing 0..3) — fixed-scene layout
## (CharReflectionUniform, src/player.rs:775-782; facing = Facing::as_f32).
func char_info() -> Vector4:
	return Vector4(pos.x, pos.y, 1.0 if in_water else 0.0, float(facing))


## char_anim = (bob_px, walk_phase, jump_height, wade_depth).
func char_anim() -> Vector4:
	return Vector4(bob_px, walk_phase, jump_z, wade_depth)


## Both water-shader uniforms; feed to WaterCanvas.set_char(info, anim).
func char_uniforms() -> Dictionary:
	return {"char_info": char_info(), "char_anim": char_anim()}


## The RGBA8 pixels (20x28, row-major) currently uploaded to the sprite. Handy for
## tests and pixel-exact captures (ImageTexture.get_image() does not follow update()).
func sprite_pixels() -> PackedByteArray:
	return _sprite_buf


## PlayerShadowOccluder as (view_x, view_y, body_height_px, foot_radius_px) for the
## world-FX shadow mask. While swimming the cast shadow is switched off (0, 0) exactly
## like Bevy (src/player.rs:832-844).
func shadow_info() -> Vector4:
	if swimming:
		return Vector4(pos.x, pos.y, 0.0, 0.0)
	return Vector4(pos.x, pos.y, PLAYER_SHADOW_BODY_HEIGHT, PLAYER_SHADOW_FOOT_RADIUS)


# ======================================================================================
# Visuals: 20x28 painted sprite + contact shadow (render_player_sprite / render_player_shadow)
# ======================================================================================

func _setup_visuals() -> void:
	_shadow_textures = PlayerArt.shadow_textures()
	var zero := PackedByteArray()
	zero.resize(SPRITE_W * SPRITE_H * 4)
	_sprite_img = Image.create_from_data(SPRITE_W, SPRITE_H, false, Image.FORMAT_RGBA8, zero)
	_sprite_tex = ImageTexture.create_from_image(_sprite_img)

	sprite = Sprite2D.new()
	sprite.name = "Sprite"
	sprite.centered = true
	sprite.texture = _sprite_tex
	sprite.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	add_child(sprite)

	shadow_sprite = Sprite2D.new()
	shadow_sprite.name = "Shadow"
	shadow_sprite.centered = true
	shadow_sprite.texture = _shadow_textures[0] if _shadow_textures.size() > 0 else null
	shadow_sprite.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	add_child(shadow_sprite)
	move_child(shadow_sprite, 0)  # shadow draws below the explorer sprite


func _maybe_follow_scene(core) -> void:
	if core == null or not core.has_method("revision") or not core.has_method("scene_kind"):
		return
	var rev: int = int(core.revision())
	if rev == scene_revision:
		return
	scene_revision = rev
	# src/player.rs:361-374: teleport to the scene start and clear the transient state.
	var start: Vector2 = scene_start(int(core.scene_kind()))
	pos = start
	prev_pos = start
	jump_z = 0.0
	jump_vel = 0.0
	wading = false
	swimming = false
	was_in_water = false
	was_swimming = false
	wade_depth = 0.0
	swim_phase = 0.0
	in_water = false
	bob_px = 0.0
	moved_dist = 0.0


## Mirrors render_player_sprite + render_player_shadow positioning:
##   node.position        = (round(pos.x), round(pos.y))                         feet
##   sprite.position      = (0, -round(jump_z) - 14)      -> view centre (round(x), round(y) - 14 - round(jump_z))
##   shadow.position      = (0, 1)                        -> view centre (round(x), round(y) + 1)
##   shadow frame level   = shadow_level(jump_z)  (18x6 / 14x5 / 10x4)
##   shadow hidden while swimming.
func _sync_visuals(force_redraw: bool = false) -> void:
	if sprite == null:
		return
	var snapped_x: float = round(pos.x)
	var snapped_y: float = round(pos.y)
	var lift: float = round(jump_z)
	position = Vector2(snapped_x, snapped_y)
	sprite.position = Vector2(0.0, -lift - float(SPRITE_H) * 0.5)
	shadow_sprite.position = Vector2(0.0, 1.0)
	var level: int = shadow_level(maxf(jump_z, 0.0))
	if _shadow_textures.size() > level:
		shadow_sprite.texture = _shadow_textures[level]
	shadow_sprite.visible = not swimming

	var bytes: PackedByteArray = draw_character_pixels(facing, walk_phase, swim_phase, wading, swimming, wade_depth, jump_z > 0.8, elapsed)
	if force_redraw or bytes != _sprite_buf:
		_apply_sprite_pixels(bytes)


func _apply_sprite_pixels(bytes: PackedByteArray) -> void:
	if bytes.size() != SPRITE_W * SPRITE_H * 4:
		push_error("Player: draw_character_pixels returned %d bytes, expected %d" % [bytes.size(), SPRITE_W * SPRITE_H * 4])
		return
	_sprite_buf = bytes
	_sprite_img = Image.create_from_data(SPRITE_W, SPRITE_H, false, Image.FORMAT_RGBA8, bytes)
	_sprite_tex.update(_sprite_img)


# ======================================================================================
# Water-core glue (duck-typed)
# ======================================================================================

func _view_to_sim(vx: float, vy: float) -> Vector2:
	# WaterSim::view_to_sim (src/water.rs:3266-3271): view_px * (sim_w / view_w).
	return Vector2(vx * float(SIM_W) / float(VIEW_W), vy * float(SIM_H) / float(VIEW_H))


func _inject_disturbance(core, x: float, y: float, radius: float, strength: float) -> void:
	if core != null and core.has_method("inject_disturbance_view"):
		core.inject_disturbance_view(x, y, radius, strength)


func _inject_wake_segment(core, x0: int, y0: int, x1: int, y1: int, radius: float, strength: float) -> void:
	if core != null and core.has_method("inject_wake_segment"):
		core.inject_wake_segment(x0, y0, x1, y1, radius, strength)


func _as_vec3(v):
	if v is Vector3:
		return v
	if v is PackedFloat32Array and v.size() >= 3:
		return Vector3(v[0], v[1], v[2])
	if v is Array and v.size() >= 3:
		return Vector3(float(v[0]), float(v[1]), float(v[2]))
	return null


# ======================================================================================
# Procedural sprite: direct port of draw_character_pixels (src/player.rs:899-1276)
# ======================================================================================

static func _blend_px(src: Array, tint: Array, alpha: float, out_a: int) -> Array:
	return [
		int(round(float(src[0]) * (1.0 - alpha) + float(tint[0]) * alpha)),
		int(round(float(src[1]) * (1.0 - alpha) + float(tint[1]) * alpha)),
		int(round(float(src[2]) * (1.0 - alpha) + float(tint[2]) * alpha)),
		out_a,
	]


static func _set_px(buf: PackedByteArray, x: int, y: int, c: Array) -> void:
	if x >= 0 and y >= 0 and x < SPRITE_W and y < SPRITE_H:
		var idx: int = (y * SPRITE_W + x) * 4
		buf[idx] = c[0]
		buf[idx + 1] = c[1]
		buf[idx + 2] = c[2]
		buf[idx + 3] = c[3]


static func _submerge_px_style(base: Array, py: int, waterline_y: int, t_elapsed: float, local_tint: Array) -> Array:
	var deep_sub: int = py - waterline_y
	var wobble_x: int = 1 if (deep_sub >= 1 and ((py + int(t_elapsed * 3.8)) & 1) == 0) else 0
	var tint: Array
	if deep_sub >= 3:
		tint = local_tint
	elif deep_sub >= 1:
		tint = _blend_px(COLOR_SHALLOW, local_tint, 0.45, 255)
	else:
		tint = COLOR_SHOAL
	var mix_a: float = clampf(0.48 + float(deep_sub) * 0.09, 0.48, 0.80)
	var out_a: int = int(clampf(196.0 - float(deep_sub) * 22.0, 96.0, 196.0))
	return [wobble_x, _blend_px(base, tint, mix_a, out_a)]


static func _draw_face(buf: PackedByteArray, p_facing: int, y0: int) -> void:
	const HAIR := [128, 80, 48, 255]
	const SKIN := [242, 202, 166, 255]
	const SKIN_SHAD := [202, 156, 124, 255]
	const EYE := [32, 32, 46, 255]
	const HOOD_DARK := [38, 92, 62, 255]
	if p_facing == FACING_DOWN:
		for fy in range(4, 10):
			for fx in range(6, 14):
				var c: Array
				if fy == 4:
					c = HAIR
				elif fy == 5:
					c = SKIN_SHAD
				else:
					c = SKIN
				_set_px(buf, fx, y0 + fy, c)
		_set_px(buf, 8, y0 + 7, EYE)
		_set_px(buf, 11, y0 + 7, EYE)
	elif p_facing == FACING_UP:
		for fy in range(6, 12):
			_set_px(buf, 9, y0 + fy, HOOD_DARK)
			_set_px(buf, 10, y0 + fy, HOOD_DARK)
	elif p_facing == FACING_LEFT:
		for fy in range(4, 10):
			for fx in range(5, 10):
				var cl: Array
				if fy == 4 or fx == 9:
					cl = HAIR
				elif fy == 5:
					cl = SKIN_SHAD
				else:
					cl = SKIN
				_set_px(buf, fx, y0 + fy, cl)
		_set_px(buf, 6, y0 + 7, EYE)
	else:  # FACING_RIGHT
		for fy in range(4, 10):
			for fx in range(10, 15):
				var cr: Array
				if fy == 4 or fx == 10:
					cr = HAIR
				elif fy == 5:
					cr = SKIN_SHAD
				else:
					cr = SKIN
				_set_px(buf, fx, y0 + fy, cr)
		_set_px(buf, 13, y0 + 7, EYE)


## Paints the explorer for the given pose into a 20x28 RGBA8 buffer (row-major from the
## top-left). Exact port of `draw_character_pixels` (src/player.rs:899-1276); callers pass
## `airborne = jump_z > 0.8` like render_player_sprite does.
static func draw_character_pixels(p_facing: int, walk_phase: float, swim_phase: float, wading: bool, swimming: bool, wade_depth: float, airborne: bool, t_elapsed: float) -> PackedByteArray:
	var rgba := PackedByteArray()
	rgba.resize(SPRITE_W * SPRITE_H * 4)

	const OUTLINE := [24, 28, 38, 255]
	const HOOD_HI := [110, 192, 108, 255]
	const HOOD_MID := [66, 140, 86, 255]
	const HOOD_DARK := [38, 92, 62, 255]
	const SKIN := [242, 202, 166, 255]
	const SKIN_SHAD := [202, 156, 124, 255]
	const HAIR := [128, 80, 48, 255]
	const EYE := [32, 32, 46, 255]
	const TUNIC := [232, 180, 96, 255]
	const SATCHEL := [132, 82, 48, 255]
	const BOOT_HI := [106, 68, 44, 255]
	const BOOT := [74, 46, 30, 255]
	const SHADOW := [18, 32, 44, 110]

	# --- Deep-Water Swimming Pose (head + hood + shoulders + animated sweeping arms) ---
	if swimming and not airborne:
		var moving: bool = walk_phase > 0.0
		var bob: int = -1 if sin(swim_phase) > 0.35 else 0
		var wl: int = 20
		var y0: int = 8 + bob
		var water_tint: Array = depth_water_tint(wade_depth)
		var foam_tint: Array = [COLOR_FOAM[0], COLOR_FOAM[1], COLOR_FOAM[2], 225]
		var aqua_tint: Array = [COLOR_SHOAL[0], COLOR_SHOAL[1], COLOR_SHOAL[2], 200]

		# 1. Faint submerged torso/kick silhouette visible beneath the clear surface.
		var kick_sway: int = 0
		if sin(swim_phase) > 0.25:
			kick_sway = 1
		elif sin(swim_phase) < -0.25:
			kick_sway = -1
		for sy in range(wl + 1, 25):
			var depth_below: int = sy - wl
			var row_w: int = 5 if depth_below <= 2 else 4
			var sway: int = kick_sway if depth_below >= 3 else 0
			var out_a: int = maxi(130 - depth_below * 22, 56)
			for x in range(10 - row_w + sway, 10 + row_w + sway):
				_set_px(rgba, x, sy, _blend_px(HOOD_DARK, water_tint, 0.65, out_a))

		# 2. Animated sweeping arms breaking the waterline.
		var stroke: float = sin(swim_phase) if moving else 0.0
		var reach_dx: int
		if moving:
			if stroke > 0.35:
				reach_dx = 2
			elif stroke < -0.35:
				reach_dx = 1
			else:
				reach_dx = 2
		elif sin(t_elapsed * 2.8) > 0.25:
			reach_dx = 1
		else:
			reach_dx = 0
		var arm_y_l: int = wl - 2 + (-1 if (moving and cos(swim_phase) > 0.25) else 1)
		var arm_y_r: int = wl - 2 + (-1 if (moving and cos(swim_phase) < -0.25) else 1)
		var lx: int = 2 - mini(reach_dx, 1)
		var rx: int = 17 + mini(reach_dx, 1)
		for arm in [[lx, arm_y_l, -1], [rx, arm_y_r, 1]]:
			var ax: int = arm[0]
			var ay: int = arm[1]
			var side: int = arm[2]
			_set_px(rgba, ax - side * 2, ay, HOOD_MID)
			_set_px(rgba, ax - side, ay, HOOD_HI)
			_set_px(rgba, ax - side, ay - 1, OUTLINE)
			_set_px(rgba, ax, ay, SKIN)
			_set_px(rgba, ax, ay - 1, OUTLINE)
			_set_px(rgba, ax, ay + 1, aqua_tint)
			if moving:
				_set_px(rgba, ax + side, ay, foam_tint)

		# 3. Buoyant hooded head & rounded shoulders sitting cleanly above the waterline.
		for dy in range(0, 13):
			var x_min: int
			var x_max: int
			if dy == 0:
				x_min = 7
				x_max = 12
			elif dy == 1:
				x_min = 6
				x_max = 13
			elif dy <= 4:
				x_min = 5
				x_max = 14
			elif dy <= 9:
				x_min = 4
				x_max = 15
			elif dy <= 11:
				x_min = 3
				x_max = 16
			else:
				x_min = 4
				x_max = 15
			var py: int = y0 + dy
			if py > wl:
				continue
			for x in range(x_min, x_max + 1):
				var is_edge: bool = x == x_min or x == x_max or dy == 0
				var col: Array
				if is_edge:
					col = OUTLINE
				elif dy <= 4 or (x <= 7 and dy <= 10):
					col = HOOD_HI
				elif x >= 13 or dy >= 11:
					col = HOOD_DARK
				else:
					col = HOOD_MID
				_set_px(rgba, x, py, col)
		_draw_face(rgba, p_facing, y0)

		# 4. Curved broken bow-wave & foam collar hugging the swimmer's chest/shoulders.
		var bow_bias: int = 0
		if p_facing == FACING_LEFT:
			bow_bias = -1
		elif p_facing == FACING_RIGHT:
			bow_bias = 1
		for x in range(3, 17):
			var dist_c: int = mini(absi(x - 9), absi(x - 10))
			var curve_y: int = wl - 1 if dist_c >= 5 else wl
			var phase_gap: bool = (x + int(t_elapsed * 4.0)) % 5 == 0
			if phase_gap and dist_c < 5:
				continue
			var is_bow: bool = (p_facing == FACING_DOWN and dist_c <= 3) or (p_facing == FACING_LEFT and x <= 7) or (p_facing == FACING_RIGHT and x >= 12) or dist_c == 5
			var c: Array = foam_tint if is_bow else aqua_tint
			_set_px(rgba, x + clampi(bow_bias, -1, 1), curve_y, c)
		return rgba

	# --- Dry Land & Depth-Progressive Wading Pose ---------------------------------------
	var posture: int = water_posture(wade_depth) if wading else Posture.DRY
	var sink_y: int = 0
	var submerge_px: int = 0
	match posture:
		Posture.WADE_ANKLE:
			submerge_px = 3
		Posture.WADE_KNEE:
			sink_y = 1
			submerge_px = 5
		Posture.WADE_WAIST, Posture.SWIM:
			sink_y = 2
			submerge_px = 8

	var bob: int = 0
	if walk_phase > 0.0 and not airborne:
		bob = -1 if sin(walk_phase * 2.0) > 0.0 else 0
	var stride: int = 0
	if walk_phase > 0.0:
		var s: float = sin(walk_phase)
		if s > 0.35:
			stride = 1
		elif s < -0.35:
			stride = -1

	if not wading and not airborne:
		for sx in range(6, 14):
			_set_px(rgba, sx, 25, SHADOW)
			if sx >= 7 and sx <= 12:
				_set_px(rgba, sx, 26, SHADOW)

	var left_leg_dy: int = -1 if stride == 1 else 0
	var right_leg_dy: int = -1 if stride == -1 else 0

	var bob_wl: int = 1 if sin(t_elapsed * 4.2) > 0.55 else 0
	var waterline_y: int = clampi(25 - submerge_px + bob_wl, 16, 23)
	var local_tint: Array = depth_water_tint(wade_depth)

	# Boots / legs (sink smoothly downward as water deepens).
	for leg in [[6, left_leg_dy], [11, right_leg_dy]]:
		var blx: int = leg[0]
		var ldy: int = leg[1]
		for by in range(21, 25):
			for bx in range(blx, blx + 3):
				var is_edge: bool = bx == blx or bx == blx + 2 or by == 21 or by == 24
				var base_col: Array
				if is_edge:
					base_col = OUTLINE
				elif by == 22:
					base_col = BOOT_HI
				else:
					base_col = BOOT
				var py2: int = by + ldy + sink_y
				if wading and py2 >= waterline_y:
					var sub: Array = _submerge_px_style(base_col, py2, waterline_y, t_elapsed, local_tint)
					_set_px(rgba, bx + int(sub[0]), py2, sub[1])
				else:
					_set_px(rgba, bx, py2, base_col)

	# Cloak, torso, hood.
	var y0b: int = 2 + bob + sink_y
	for dy in range(0, 19):
		var x_min2: int
		var x_max2: int
		if dy == 0:
			x_min2 = 7
			x_max2 = 12
		elif dy == 1:
			x_min2 = 6
			x_max2 = 13
		elif dy <= 4:
			x_min2 = 5
			x_max2 = 14
		elif dy <= 10:
			x_min2 = 4
			x_max2 = 15
		elif dy <= 16:
			x_min2 = 3
			x_max2 = 16
		else:
			x_min2 = 4
			x_max2 = 15
		var py3: int = y0b + dy
		for x in range(x_min2, x_max2 + 1):
			var is_edge2: bool = x == x_min2 or x == x_max2 or dy == 0 or dy == 18
			var col2: Array
			if is_edge2:
				col2 = OUTLINE
			elif dy <= 4 or (x <= 7 and dy <= 12):
				col2 = HOOD_HI
			elif dy >= 15 or x >= 13:
				col2 = HOOD_DARK
			else:
				col2 = HOOD_MID
			if not is_edge2 and dy == 13:
				col2 = SATCHEL
			elif not is_edge2 and dy == 14 and x >= 8 and x <= 11 and p_facing != FACING_UP:
				col2 = TUNIC
			if wading and py3 >= waterline_y:
				var sub2: Array = _submerge_px_style(col2, py3, waterline_y, t_elapsed, local_tint)
				_set_px(rgba, x + int(sub2[0]), py3, sub2[1])
			else:
				_set_px(rgba, x, py3, col2)

	_draw_face(rgba, p_facing, y0b)

	# Subtle hugged waterline meniscus (boot rims when ankle-deep; curved ring when deeper).
	if wading:
		var foam_tint2: Array = [COLOR_FOAM[0], COLOR_FOAM[1], COLOR_FOAM[2], 215]
		var aqua_tint2: Array = [COLOR_SHOAL[0], COLOR_SHOAL[1], COLOR_SHOAL[2], 195]
		if posture == Posture.WADE_ANKLE:
			for x in range(5, 9):
				_set_px(rgba, x, waterline_y, foam_tint2 if x == 7 else aqua_tint2)
			for x in range(11, 15):
				_set_px(rgba, x, waterline_y, foam_tint2 if x == 12 else aqua_tint2)
			if walk_phase > 0.0 and sin(walk_phase * 2.0) > 0.0:
				_set_px(rgba, 9, waterline_y, aqua_tint2)
				_set_px(rgba, 10, waterline_y, aqua_tint2)
		else:
			# Knee / waist-deep: crisp broken curved meniscus wrapping the lower cloak.
			for x in range(3, 17):
				var dist_c2: int = mini(absi(x - 9), absi(x - 10))
				var wy: int = waterline_y - 1 if dist_c2 >= 5 else waterline_y
				if (x + int(t_elapsed * 3.0)) % 5 == 0 and dist_c2 < 5:
					continue
				var c2: Array = aqua_tint2 if dist_c2 >= 5 else foam_tint2
				_set_px(rgba, x, wy, c2)
	return rgba
