extends SceneTree
## Headless tests for the fixed-scene player port (scripts/player.gd + scripts/player_art.gd).
##
## Run from the repository root:
##     godot --headless --path godot --script res://tests/test_player.gd
## Exit code 0 = every check passed, 1 = at least one failed.
##
## Covers:
##   1. constants and the pure rule functions (posture bands, speed multipliers, tint,
##      shadow levels, scene starts)
##   2. movement: 68 px/s walk, 104 sprint, x0.72 vertical, diagonal normalisation,
##      dt clamp, depth speed bands (ankle .86 / knee .72 / waist 0.66..0.55 / swim .68)
##   3. blocking via can_player_enter (deep water, axis-separated sliding)
##   4. jump/hop: 78 px/s launch (48 when swimming), g = 250, landing, held-key behaviour
##   5. facing: 4-way dominant axis exactly like src/player.rs (Down 0, Up 1, Left 2, Right 3)
##   6. wake / ripple / splash emission cadence and payloads (src/player.rs:526-621)
##   7. char_info / char_anim / shadow_info outputs and bob_px
##   8. scene-revision teleport to WaterSceneKind::player_start
##   9. pixel parity: draw_character_pixels() vs the Rust reference (SHA-256 of 23 poses
##      rendered by src/player.rs itself) + the sprite expectations from the Rust unit tests
##  10. shadow frames: procedural port vs baked golden PNGs, sizes and soft-alpha bands
##  11. node visuals: Sprite2D + ImageTexture, exact Bevy snapping, shadow level swaps,
##      shadow hidden while swimming, texture pixels == draw_character_pixels()
##  12. player_art.gd pack-atlas manifest loader (8-dir art, later world phase)

const PlayerScript := preload("res://scripts/player.gd")
const PlayerArt := preload("res://scripts/player_art.gd")

const DT: float = 1.0 / 60.0
const GOLDEN_SHADOW_DIR := "res://tests/golden/player"
const GOLDEN_MANIFEST := "res://tests/golden/player/manifest.json"
const EPS: float = 1e-3

var _passed: int = 0
var _failed: int = 0


# ======================================================================================
# Fakes (duck-typed water cores)
# ======================================================================================

class FakeCore:
	extends RefCounted

	var depth: float = 0.0
	var depth_fn: Callable = Callable()
	var enter_fn: Callable = Callable()
	var disturbances: Array = []
	var wakes: Array = []

	func _init(flat_depth: float = 0.0) -> void:
		depth = flat_depth

	func wading_depth(x: float, y: float) -> float:
		if depth_fn.is_valid():
			return float(depth_fn.call(x, y))
		return depth

	func can_player_enter(x: float, y: float) -> bool:
		if enter_fn.is_valid():
			return bool(enter_fn.call(x, y))
		return true

	func can_player_stand(_x: float, _y: float) -> bool:
		return true

	func inject_disturbance_view(x: float, y: float, radius: float, strength: float) -> bool:
		disturbances.append([x, y, radius, strength])
		return true

	func inject_wake_segment(x0: int, y0: int, x1: int, y1: int, radius: float, strength: float) -> void:
		wakes.append([x0, y0, x1, y1, radius, strength])


class SceneCore:
	extends RefCounted

	var rev: int = 1
	var kind: int = 2
	var disturbances: Array = []

	func wading_depth(_x: float, _y: float) -> float:
		return 0.0

	func can_player_enter(_x: float, _y: float) -> bool:
		return true

	func inject_disturbance_view(x: float, y: float, radius: float, strength: float) -> bool:
		disturbances.append([x, y, radius, strength])
		return true

	func revision() -> int:
		return rev

	func scene_kind() -> int:
		return kind


# ======================================================================================
# Harness
# ======================================================================================

func _initialize() -> void:
	await _run()
	print("PLAYER TEST: %d passed, %d failed" % [_passed, _failed])
	quit(1 if _failed > 0 else 0)


func _check(cond: bool, label: String) -> void:
	if cond:
		_passed += 1
		print("  ok   ", label)
	else:
		_failed += 1
		push_error("FAIL: " + label)
		print("  FAIL ", label)


func _approx(a: float, b: float, eps: float = EPS) -> bool:
	return absf(a - b) <= eps


func _new_player(start: Vector2 = Vector2(100.0, 120.0)):
	var p = PlayerScript.new()
	p.auto_step = false
	p.pos = start
	p.prev_pos = start
	return p


func _steps(p, core, input: Dictionary, count: int, dt: float = DT) -> void:
	for i in range(count):
		p.step(dt, input, core)


func _alpha_bounds(b: PackedByteArray) -> Array:
	var x0: int = 999
	var x1: int = -1
	var y0: int = 999
	var y1: int = -1
	for y in range(28):
		for x in range(20):
			if b[(y * 20 + x) * 4 + 3] > 0:
				x0 = mini(x0, x)
				x1 = maxi(x1, x)
				y0 = mini(y0, y)
				y1 = maxi(y1, y)
	return [x0, x1, y0, y1]


func _px(b: PackedByteArray, x: int, y: int) -> Array:
	var i: int = (y * 20 + x) * 4
	return [b[i], b[i + 1], b[i + 2], b[i + 3]]


func _sha256(bytes: PackedByteArray) -> String:
	var hc := HashingContext.new()
	hc.start(HashingContext.HASH_SHA256)
	hc.update(bytes)
	return hc.finish().hex_encode()


func _enter_until(limit: float, axis: String = "x") -> Callable:
	# allow only coordinates <= limit along `axis`
	if axis == "x":
		return func(x: float, _y: float) -> bool: return x <= limit
	return func(_x: float, y: float) -> bool: return y <= limit


func _depth_split_x(x_split: float, left: float, right: float) -> Callable:
	return func(x: float, _y: float) -> float: return left if x < x_split else right


func _run() -> void:
	_test_constants_and_rules()
	_test_movement()
	_test_blocking()
	_test_jump()
	_test_facing()
	_test_emission()
	_test_uniforms()
	_test_scene_revision()
	await _test_pixels()
	_test_shadow_frames()
	await _test_node_visuals()
	_test_pack_atlas()


# --- 1. constants & pure rules ---------------------------------------------------------
func _test_constants_and_rules() -> void:
	print("[1] constants and pure rule functions")
	_check(PlayerScript.WALK_SPEED_PX == 68.0, "WALK_SPEED_PX == 68")
	_check(PlayerScript.SPRINT_SPEED_PX == 104.0, "SPRINT_SPEED_PX == 104")
	_check(PlayerScript.SWIM_SPEED_MULT == 0.68, "SWIM_SPEED_MULT == 0.68")
	_check(PlayerScript.MAX_WADE_DEPTH == 0.36, "MAX_WADE_DEPTH == 0.36")
	_check(PlayerScript.SPRITE_W == 20 and PlayerScript.SPRITE_H == 28, "sprite cell 20x28")
	_check(PlayerScript.VIEW_W == 480 and PlayerScript.VIEW_H == 270, "view 480x270")
	_check(PlayerScript.PLAYER_SHADOW_BODY_HEIGHT == 24.0 and PlayerScript.PLAYER_SHADOW_FOOT_RADIUS == 7.0, "shadow body height 24 / foot radius 7")
	_check(PlayerScript.JUMP_VEL == 78.0 and PlayerScript.SWIM_JUMP_VEL == 48.0 and PlayerScript.GRAVITY_PX == 250.0, "jump 78/48, gravity 250")
	_check(PlayerScript.FACING_DOWN == 0 and PlayerScript.FACING_UP == 1 and PlayerScript.FACING_LEFT == 2 and PlayerScript.FACING_RIGHT == 3, "Facing::as_f32 mapping Down 0, Up 1, Left 2, Right 3")

	# water posture bands (port of src/player.rs water_posture_transitions_match_depth_bands)
	_check(PlayerScript.water_posture(0.0) == PlayerScript.Posture.DRY, "depth 0.0 -> Dry")
	_check(PlayerScript.water_posture(0.001) == PlayerScript.Posture.DRY, "depth 0.001 -> Dry")
	_check(PlayerScript.water_posture(0.0011) == PlayerScript.Posture.WADE_ANKLE, "depth 0.0011 -> WadeAnkle")
	_check(PlayerScript.water_posture(0.08) == PlayerScript.Posture.WADE_ANKLE, "depth 0.08 -> WadeAnkle")
	_check(PlayerScript.water_posture(0.14) == PlayerScript.Posture.WADE_ANKLE, "depth 0.14 -> WadeAnkle")
	_check(PlayerScript.water_posture(0.1401) == PlayerScript.Posture.WADE_KNEE, "depth 0.1401 -> WadeKnee")
	_check(PlayerScript.water_posture(0.20) == PlayerScript.Posture.WADE_KNEE, "depth 0.20 -> WadeKnee")
	_check(PlayerScript.water_posture(0.25) == PlayerScript.Posture.WADE_KNEE, "depth 0.25 -> WadeKnee")
	_check(PlayerScript.water_posture(0.2501) == PlayerScript.Posture.WADE_WAIST, "depth 0.2501 -> WadeWaist")
	_check(PlayerScript.water_posture(0.32) == PlayerScript.Posture.WADE_WAIST, "depth 0.32 -> WadeWaist")
	_check(PlayerScript.water_posture(0.36) == PlayerScript.Posture.WADE_WAIST, "depth 0.36 (MAX_WADE_DEPTH) -> WadeWaist")
	_check(PlayerScript.water_posture(0.3601) == PlayerScript.Posture.SWIM, "depth 0.3601 -> Swim")
	_check(PlayerScript.water_posture(0.85) == PlayerScript.Posture.SWIM, "depth 0.85 -> Swim")

	# water_speed_mult (player.rs:53-65)
	var P = PlayerScript.Posture
	_check(PlayerScript.water_speed_mult(P.DRY, 0.0) == 1.0, "speed mult dry == 1.0")
	_check(PlayerScript.water_speed_mult(P.WADE_ANKLE, 0.08) == 0.86, "speed mult ankle == 0.86")
	_check(PlayerScript.water_speed_mult(P.WADE_KNEE, 0.20) == 0.72, "speed mult knee == 0.72")
	_check(_approx(PlayerScript.water_speed_mult(P.WADE_WAIST, 0.25), 0.66), "speed mult waist at 0.25 == 0.66")
	_check(_approx(PlayerScript.water_speed_mult(P.WADE_WAIST, 0.36), 0.55), "speed mult waist at 0.36 == 0.55")
	_check(_approx(PlayerScript.water_speed_mult(P.WADE_WAIST, 0.35), 0.56), "speed mult waist at 0.35 == 0.56")
	_check(PlayerScript.water_speed_mult(P.SWIM, 0.70) == 0.68, "speed mult swim == 0.68")
	var s_ankle: float = PlayerScript.water_speed_mult(P.WADE_ANKLE, 0.08)
	var s_knee: float = PlayerScript.water_speed_mult(P.WADE_KNEE, 0.20)
	var s_waist: float = PlayerScript.water_speed_mult(P.WADE_WAIST, 0.35)
	var s_swim: float = PlayerScript.water_speed_mult(P.SWIM, 0.70)
	_check(s_ankle > s_knee and s_knee > s_waist, "wading slows progressively: ankle > knee > waist")
	_check(s_swim > s_waist, "swimming (>0.36) is faster than waist-deep wading")

	# depth tint bands (src/player.rs:67-80)
	_check(PlayerScript.depth_water_tint(0.10) == PlayerScript.COLOR_SHOAL, "tint <0.16 shoal")
	_check(PlayerScript.depth_water_tint(0.16) == PlayerScript.COLOR_SHALLOW, "tint 0.16 shallow")
	_check(PlayerScript.depth_water_tint(0.34) == PlayerScript.COLOR_MID, "tint 0.34 mid")
	_check(PlayerScript.depth_water_tint(0.54) == PlayerScript.COLOR_DEEP, "tint 0.54 deep")
	_check(PlayerScript.depth_water_tint(0.74) == PlayerScript.COLOR_ABYSS, "tint 0.74 abyss")

	# shadow levels (port of player_shadow_steps_with_jump_height_and_hides_while_swimming)
	_check(PlayerScript.shadow_level(0.0) == 0, "shadow_level(0.0) == 0")
	_check(PlayerScript.shadow_level(2.5) == 0, "shadow_level(2.5) == 0")
	_check(PlayerScript.shadow_level(2.6) == 1, "shadow_level(2.6) == 1")
	_check(PlayerScript.shadow_level(7.5) == 1, "shadow_level(7.5) == 1")
	_check(PlayerScript.shadow_level(7.6) == 2, "shadow_level(7.6) == 2")
	_check(PlayerScript.shadow_level(30.0) == 2, "shadow_level(30.0) == 2")

	# player starts per scene (src/water.rs:143-151)
	_check(PlayerScript.scene_start(0) == Vector2(72.0, 162.0), "Cenote start (72,162)")
	_check(PlayerScript.scene_start(1) == Vector2(112.0, 224.0), "River start (112,224)")
	_check(PlayerScript.scene_start(2) == Vector2(216.0, 82.0), "Beach start (216,82)")
	_check(PlayerScript.scene_start(3) == Vector2(240.0, 236.0), "Pond start (240,236)")
	_check(PlayerScript.scene_start(4) == Vector2(240.0, 246.0), "Swamp start (240,246)")
	_check(PlayerScript.scene_start(5) == Vector2(240.0, 208.0), "Ocean start (240,208)")


# --- 2. movement ------------------------------------------------------------------------
func _test_movement() -> void:
	print("[2] movement speeds")
	var core := FakeCore.new(0.0)
	var p = _new_player()
	_steps(p, core, {"right": true}, 60)
	_check(_approx(p.pos.x, 168.0) and _approx(p.pos.y, 120.0), "walk right 1s = 68 px (x 100 -> 168, got %.4f,%.4f)" % [p.pos.x, p.pos.y])
	_check(_approx(p.walk_phase, 9.5), "walk_phase advances at 9.5 rad/s while walking (got %.4f)" % p.walk_phase)
	_check(p.sprinting == false, "sprinting false without Shift")
	p.free()

	p = _new_player()
	_steps(p, core, {"right": true, "sprint": true}, 60)
	_check(_approx(p.pos.x, 204.0), "sprint right 1s = 104 px (got %.4f)" % p.pos.x)
	_check(_approx(p.walk_phase, 14.0), "walk_phase advances at 14.0 rad/s while sprinting (got %.4f)" % p.walk_phase)
	_check(p.sprinting == true, "sprinting true with Shift")
	p.free()

	p = _new_player()
	_steps(p, core, {"down": true}, 60)
	_check(_approx(p.pos.y, 120.0 + 68.0 * 0.72) and _approx(p.pos.x, 100.0), "walk down 1s = 68*0.72 = 48.96 px in y (got dy %.4f)" % (p.pos.y - 120.0))
	p.free()

	p = _new_player()
	_steps(p, core, {"up": true}, 60)
	_check(_approx(p.pos.y, 120.0 - 48.96), "walk up 1s = -48.96 px in y")
	p.free()

	# diagonal intent is normalised before the y foreshortening
	p = _new_player()
	_steps(p, core, {"right": true, "down": true}, 60)
	_check(_approx(p.pos.x, 100.0 + 68.0 / sqrt(2.0)), "diagonal x = 68/sqrt2 (got %.4f)" % (p.pos.x - 100.0))
	_check(_approx(p.pos.y, 120.0 + 68.0 * 0.72 / sqrt(2.0)), "diagonal y = 68*0.72/sqrt2 (got %.4f)" % (p.pos.y - 120.0))
	p.free()

	# explicit dir vector adds to the bools and is normalised too
	p = _new_player()
	p.step(DT, {"dir": Vector2(1.0, 0.0)}, core)
	_check(_approx(p.pos.x, 100.0 + 68.0 * DT), "input.dir Vector2 drives movement")
	p.free()

	# dt is clamped to 0.05 s like Bevy (time.delta_secs().min(0.05))
	p = _new_player()
	p.step(1.0, {"right": true}, core)
	_check(_approx(p.pos.x, 100.0 + 68.0 * 0.05), "step(1.0) moves at most 68*0.05 = 3.4 px (got %.4f)" % (p.pos.x - 100.0))
	_check(_approx(p.elapsed, 1.0), "elapsed uses the raw (unclamped) delta")
	p.free()

	# depth speed bands, 1 s of walking right from x=100
	var cases := [
		[0.08, 68.0 * 0.86, "ankle 0.08 -> x0.86"],
		[0.20, 68.0 * 0.72, "knee 0.20 -> x0.72"],
		[0.30, 68.0 * 0.61, "waist 0.30 -> x0.61"],
		[0.60, 68.0 * 0.68, "swim 0.60 -> x0.68"],
	]
	for c in cases:
		var wcore := FakeCore.new(float(c[0]))
		var wp = _new_player()
		_steps(wp, wcore, {"right": true}, 60)
		var expected: float = 100.0 + float(c[1])
		_check(_approx(wp.pos.x, expected), "walk in %s: %.3f px/s (got %.4f)" % [c[2], float(c[1]), wp.pos.x - 100.0])
		wp.free()

	var score := FakeCore.new(0.60)
	p = _new_player()
	_steps(p, score, {"right": true, "sprint": true}, 60)
	_check(_approx(p.pos.x, 100.0 + 104.0 * 0.68), "sprint swim 1s = 104*0.68 = 70.72 px (got %.4f)" % (p.pos.x - 100.0))
	p.free()

	# swim phase cadence while moving vs treading idle
	score = FakeCore.new(0.60)
	p = _new_player()
	_steps(p, score, {"right": true}, 60)
	_check(_approx(p.swim_phase, 6.2), "swim_phase 6.2 rad/s moving (got %.4f)" % p.swim_phase)
	p.free()

	# no input -> no movement, walk_phase resets, swim phase treads
	score = FakeCore.new(0.60)
	p = _new_player()
	p.walk_phase = 4.0
	_steps(p, score, {}, 60)
	_check(p.pos == Vector2(100.0, 120.0), "no input: position unchanged")
	_check(p.walk_phase == 0.0, "no movement: walk_phase resets to 0")
	_check(_approx(p.swim_phase, 2.1), "idle in deep water: swim_phase treads at 2.1 rad/s (got %.4f)" % p.swim_phase)
	p.free()


# --- 3. blocking ------------------------------------------------------------------------
func _test_blocking() -> void:
	print("[3] blocking by can_player_enter")
	# deep water beyond x=240 where the core refuses entry
	var core := FakeCore.new(0.0)
	core.depth_fn = _depth_split_x(240.0, 0.0, 0.6)
	core.enter_fn = _enter_until(240.0, "x")
	var p = _new_player(Vector2(239.5, 120.0))
	_steps(p, core, {"right": true}, 60)
	_check(p.pos.x == 239.5 and p.pos.y == 120.0, "blocked by can_player_enter=false: x stays 239.5 (got %.4f)" % p.pos.x)
	_check(p.wading == false and p.swimming == false and p.in_water == false, "never enters the refused deep water")
	_check(p.walk_phase == 0.0 and p.moved_dist == 0.0, "blocked movement yields moved_dist 0 and walk_phase 0")
	p.free()

	# axis-separated sliding: x blocked, y still moves (src/player.rs:460-473)
	core = FakeCore.new(0.0)
	core.enter_fn = _enter_until(100.5, "x")
	p = _new_player(Vector2(100.0, 100.0))
	p.step(DT, {"right": true, "down": true}, core)
	_check(p.pos.x == 100.0, "x axis blocked at wall")
	_check(_approx(p.pos.y, 100.0 + 68.0 * 0.72 / sqrt(2.0) * DT, 1e-5), "y axis still slides when x is blocked (got %.4f)" % (p.pos.y - 100.0))
	_check(_approx(p.moved_dist, 68.0 * 0.72 / sqrt(2.0) * DT, 1e-5), "moved_dist counts only the axis that moved")
	_check(_approx(p.walk_phase, 9.5 * DT, 1e-5), "walk_phase advances on partial (y) movement")
	p.free()

	# y blocked, x still moves
	core = FakeCore.new(0.0)
	core.enter_fn = _enter_until(100.5, "y")
	p = _new_player(Vector2(100.0, 100.0))
	p.step(DT, {"right": true, "down": true}, core)
	_check(p.pos.y == 100.0 and _approx(p.pos.x, 100.0 + 68.0 * DT / sqrt(2.0), 1e-5), "x axis still slides when y is blocked")
	p.free()

	# blocked while wading: no movement, walk_phase zero, but still wading
	core = FakeCore.new(0.2)
	core.enter_fn = func(_x: float, _y: float) -> bool: return false
	p = _new_player(Vector2(50.0, 50.0))
	_steps(p, core, {"right": true}, 5)
	_check(p.pos == Vector2(50.0, 50.0) and p.wading == true and p.walk_phase == 0.0, "fully blocked in shallows: stands wading, no stride")
	p.free()


# --- 4. jump ----------------------------------------------------------------------------
func _test_jump() -> void:
	print("[4] jump / hop")
	var core := FakeCore.new(0.0)
	var p = _new_player()
	p.step(DT, {"jump": true}, core)
	_check(_approx(p.jump_z, 78.0 * DT, 1e-6), "land jump: jump_z after 1 tick = 78*dt (got %.5f)" % p.jump_z)
	_check(_approx(p.jump_vel, 78.0 - 250.0 * DT, 1e-6), "land jump: jump_vel decreases by 250*dt")
	var max_z: float = 0.0
	var landed_at: int = -1
	for i in range(1, 90):
		p.step(DT, {}, core)
		max_z = maxf(max_z, p.jump_z)
		if landed_at < 0 and p.jump_z == 0.0:
			landed_at = i
	_check(max_z > 12.0 and max_z < 13.0, "land hop apex ~12.8 px (got %.4f)" % max_z)
	_check(landed_at > 30 and landed_at < 45, "land hop lands after ~0.63 s (landed at tick %d)" % landed_at)
	_check(p.jump_z == 0.0 and p.jump_vel == 0.0, "after landing jump_z and jump_vel are exactly 0")
	_check(core.disturbances.is_empty(), "hopping on dry land injects no water disturbance")
	p.free()

	# held jump does not relaunch mid-air
	p = _new_player()
	p.step(DT, {"jump": true}, core)
	var v_after_1: float = p.jump_vel
	p.step(DT, {"jump": true}, core)
	_check(_approx(p.jump_vel, v_after_1 - 250.0 * DT, 1e-6), "jump held: no relaunch while airborne")
	_check(p.jump_z > 2.0, "second tick is airborne")
	p.free()

	# deep water: 48 px/s hop, swimming turns off above jump_z 2.0
	var deep := FakeCore.new(0.6)
	var splashes: Array = []
	var startles: Array = []
	p = _new_player()
	p.splash.connect(func(x, y, c, s): splashes.append([x, y, c, s]))
	p.startle.connect(func(x, y, r): startles.append([x, y, r]))
	p.step(DT, {"jump": true}, deep)
	_check(_approx(p.jump_vel, 48.0 - 250.0 * DT, 1e-6), "swim jump: launch velocity is 48 px/s (got %.4f after 1 tick)" % (p.jump_vel + 250.0 * DT))
	_check(p.swimming == true, "jump_z 0.8 <= 2.0: still swimming on the first tick")
	var max_z2: float = 0.0
	var saw_air_over_water: bool = false
	var saw_swim_off: bool = false
	for i in range(1, 90):
		p.step(DT, {}, deep)
		max_z2 = maxf(max_z2, p.jump_z)
		if p.jump_z > 2.0:
			if p.swimming or p.wading or p.in_water or p.wade_depth != 0.0:
				saw_swim_off = true
			if p.char_info().z == 0.0 and p.shadow_info().z == 24.0:
				saw_air_over_water = true
	_check(max_z2 > 4.4 and max_z2 < 5.3, "swim hop apex ~5.0 px (got %.4f)" % max_z2)
	_check(not saw_swim_off, "jump_z > 2.0: not swimming, not wading, in_water false, wade_depth 0")
	_check(saw_air_over_water, "jump_z > 2.0: char_info.z == 0 and cast shadow re-enabled")
	_check(p.jump_z == 0.0 and p.swimming == true and p.in_water == true and _approx(p.wade_depth, 0.6), "swim hop lands back into deep water (swimming, wade_depth 0.6)")
	var landing: Array = []
	for dd in deep.disturbances:
		if _approx(float(dd[2]), 3.8 * 1.25):
			landing = dd
	_check(not landing.is_empty(), "just_landed in water injects the landing splash")
	if not landing.is_empty():
		_check(_approx(float(landing[2]), 3.8 * 1.25) and _approx(float(landing[3]), -2.6 * 1.35), "landing splash = (CLICK*1.25, CLICK*1.35) = (4.75, -3.51) (got %.3f, %.3f)" % [landing[2], landing[3]])
		_check(splashes.has([landing[0], landing[1], 12, 48.0]), "landing emits splash event (12 drops, speed 48)")
	_check(startles.size() >= 1 and startles[0][2] == 78.0, "landing emits fish startle event radius 78")
	_check(p.shadow_info() == Vector4(100.0, 120.0, 0.0, 0.0), "swimming: shadow_info height/radius are 0")
	p.free()


# --- 5. facing --------------------------------------------------------------------------
func _test_facing() -> void:
	print("[5] facing")
	var core := FakeCore.new(0.0)
	var cases := [
		[{"right": true}, PlayerScript.FACING_RIGHT, "right -> 3"],
		[{"left": true}, PlayerScript.FACING_LEFT, "left -> 2"],
		[{"up": true}, PlayerScript.FACING_UP, "up -> 1"],
		[{"down": true}, PlayerScript.FACING_DOWN, "down -> 0"],
		[{"up": true, "left": true}, PlayerScript.FACING_LEFT, "up+left (|x| == |y|) -> 2 (x wins ties)"],
		[{"down": true, "right": true}, PlayerScript.FACING_RIGHT, "down+right -> 3 (x wins ties)"],
		[{"dir": Vector2(0.2, 1.0)}, PlayerScript.FACING_DOWN, "dir (0.2, 1.0) -> 0 (y dominates)"],
		[{"dir": Vector2(-1.0, 0.2)}, PlayerScript.FACING_LEFT, "dir (-1.0, 0.2) -> 2"],
		[{"dir": Vector2(0.1, -3.0)}, PlayerScript.FACING_UP, "dir (0.1, -3) -> 1"],
		[{"dir": Vector2(3.0, -0.1)}, PlayerScript.FACING_RIGHT, "dir (3, -0.1) -> 3"],
	]
	for c in cases:
		var p = _new_player()
		p.step(DT, c[0], core)
		_check(p.facing == int(c[1]), "facing %s (got %d)" % [c[2], p.facing])
		_check(p.char_info().w == float(c[1]), "char_info.w carries facing %d" % int(c[1]))
		p.free()
	# zero input keeps the last facing
	var q = _new_player()
	q.facing = PlayerScript.FACING_LEFT
	q.step(DT, {}, core)
	_check(q.facing == PlayerScript.FACING_LEFT, "no input: facing unchanged")
	q.free()


# --- 6. emission cadence ----------------------------------------------------------------
func _test_emission() -> void:
	print("[6] wake / ripple / splash emission")
	# wading: wake segment every tick with depth-scaled radius and walk strength
	var core := FakeCore.new(0.08)
	var p = _new_player()
	_steps(p, core, {"right": true}, 60)
	_check(core.wakes.size() == 60, "ankle wading walking: one wake segment per tick (got %d)" % core.wakes.size())
	var w0: Array = core.wakes[0]
	_check(w0[0] == 50 and w0[1] == 60 and w0[2] == 50 and w0[3] == 60, "wake[0] sim-cell endpoints round((view-1)*0.5) = 50,60 -> 50,60 (got %s)" % [w0.slice(0, 4)])
	_check(_approx(float(w0[4]), 2.6 * (0.78 + 0.25 * (0.08 / 0.36)), 1e-4), "wading wake radius = DRAG_WAKE_RADIUS*(0.78+0.25*depth/0.36) = 2.1724 (got %.4f)" % w0[4])
	_check(_approx(float(w0[5]), -0.98 * 0.30, 1e-5), "walk wading wake strength = DRAG_WAKE_STRENGTH*0.30 = -0.294 (got %.4f)" % w0[5])
	_check(core.disturbances.size() == 1, "entering water (dry -> wading) injects exactly one splash (got %d)" % core.disturbances.size())
	var d0: Array = core.disturbances[0]
	_check(_approx(float(d0[2]), 3.8 * 0.68) and _approx(float(d0[3]), -2.6 * 0.46), "entry splash radius/strength = 2.584 / -1.196 (got %.4f / %.4f)" % [d0[2], d0[3]])
	_check(_approx(float(d0[0]), 100.0 + 68.0 * 0.86 * DT, 1e-4) and _approx(float(d0[1]), 120.0), "entry splash is at the post-move position")
	p.free()

	core = FakeCore.new(0.08)
	p = _new_player()
	_steps(p, core, {"right": true, "sprint": true}, 60)
	_check(_approx(float(core.wakes[0][5]), -0.98 * 0.48, 1e-5), "sprint wading wake strength = DRAG_WAKE_STRENGTH*0.48 = -0.4704")
	p.free()

	# swimming: radius *1.12, strength 0.44 (walk) / 0.64 (sprint)
	core = FakeCore.new(0.60)
	p = _new_player()
	_steps(p, core, {"right": true}, 10)
	_check(core.wakes.size() == 10, "swimming: one wake segment per moving tick")
	_check(_approx(float(core.wakes[0][4]), 2.6 * 1.12, 1e-4), "swimming wake radius = DRAG_WAKE_RADIUS*1.12 = 2.912")
	_check(_approx(float(core.wakes[0][5]), -0.98 * 0.44, 1e-5), "swimming walk wake strength = -0.4312")
	_check(core.disturbances.size() == 1, "swim entry splash once on the first in-water tick")
	p.free()

	core = FakeCore.new(0.60)
	p = _new_player()
	_steps(p, core, {"right": true, "sprint": true}, 10)
	_check(_approx(float(core.wakes[0][5]), -0.98 * 0.64, 1e-5), "swimming sprint wake strength = -0.6272")
	p.free()

	# wading -> swimming transition splash (radius 3.42, strength -1.508)
	core = FakeCore.new(0.0)
	core.depth_fn = _depth_split_x(101.5, 0.2, 0.6)
	p = _new_player()
	p.step(DT, {"right": true}, core)
	_check(p.wading == true and core.disturbances.size() == 1, "tick 1 stays in waist water (wading, one entry splash)")
	p.step(DT, {"right": true}, core)
	_check(p.swimming == true and p.wading == false, "tick 2 crosses into deep water and starts swimming")
	_check(core.disturbances.size() == 2, "transition adds a second splash")
	var dt2: Array = core.disturbances[1]
	_check(_approx(float(dt2[0]), 100.0 + 2.0 * 68.0 * 0.72 * DT, 1e-4) and _approx(float(dt2[1]), 120.0), "transition splash at the tick-2 position")
	_check(_approx(float(dt2[2]), 3.8 * 0.90) and _approx(float(dt2[3]), -2.6 * 0.58), "wading->swimming splash = (3.42, -1.508) (got %.4f, %.4f)" % [dt2[2], dt2[3]])
	p.free()

	# treading idle ripples in deep water: the first tick injects the entry splash, then
	# a ripple every 0.65 s at (x, y-1), radius 2.128, strength -0.52
	core = FakeCore.new(0.60)
	p = _new_player()
	p.step(DT, {}, core)
	_check(core.disturbances.size() == 1 and _approx(float(core.disturbances[0][2]), 3.8 * 0.68) and _approx(float(core.disturbances[0][3]), -2.6 * 0.46), "standing into water: tick 1 is the entry splash (2.584, -1.196)")
	var fired_at: int = -1
	for i in range(2, 40):
		p.step(DT, {}, core)
		if core.disturbances.size() == 2:
			fired_at = i
			break
	_check(fired_at >= 26 and fired_at <= 29, "treading ripple fires after idle_ripple_timer 0.45 s (tick %d)" % fired_at)
	var tread: Array = core.disturbances[1]
	_check(_approx(float(tread[0]), 100.0) and _approx(float(tread[1]), 119.0), "treading ripple at (x, y-1)")
	_check(_approx(float(tread[2]), 3.8 * 0.56) and _approx(float(tread[3]), -2.6 * 0.20), "treading ripple = (2.128, -0.52) (got %.4f, %.4f)" % [tread[2], tread[3]])
	var second_at: int = -1
	for i in range(fired_at + 1, fired_at + 60):
		p.step(DT, {}, core)
		if core.disturbances.size() == 3:
			second_at = i
			break
	_check(second_at - fired_at >= 37 and second_at - fired_at <= 41, "second ripple 0.65 s later (gap %d ticks)" % (second_at - fired_at))
	p.free()

	# no water -> no injections at all, even when jumping
	core = FakeCore.new(0.0)
	p = _new_player()
	p.step(DT, {"jump": true}, core)
	_steps(p, core, {}, 70)
	_steps(p, core, {"right": true}, 30)
	_check(core.wakes.is_empty() and core.disturbances.is_empty(), "dry land: no wake segments and no disturbances")
	p.free()

	# signals mirror the Bevy SplashBurstEvent / FishStartleQueue payloads
	core = FakeCore.new(0.08)
	p = _new_player()
	var splashes: Array = []
	p.splash.connect(func(x, y, c, s): splashes.append([x, y, c, s]))
	p.step(DT, {"right": true}, core)
	_check(splashes.size() == 1 and splashes[0][2] == 4 and splashes[0][3] == 24.0, "entry emits splash signal count 4, speed 24")
	p.free()

	# treading only in deep water: standing in ankle water injects nothing extra
	core = FakeCore.new(0.08)
	p = _new_player()
	# first tick enters the water
	p.step(DT, {}, core)
	var n_before: int = core.disturbances.size()
	_steps(p, core, {}, 60)
	_check(core.disturbances.size() == n_before, "standing still in shallows: no treading ripples")
	_check(n_before == 1, "standing still and entering water: only the entry splash")
	p.free()


# --- 7. uniforms ------------------------------------------------------------------------
func _test_uniforms() -> void:
	print("[7] char_info / char_anim / shadow_info")
	var core := FakeCore.new(0.0)
	var p = _new_player()
	p.step(DT, {}, core)
	_check(p.char_info() == Vector4(100.0, 120.0, 0.0, 3.0), "dry idle: char_info = (x, y, 0, facing Right=3)")
	_check(p.char_anim() == Vector4(0.0, 0.0, 0.0, 0.0), "dry idle: char_anim = (0, 0, 0, 0)")
	_check(p.shadow_info() == Vector4(100.0, 120.0, 24.0, 7.0), "dry: shadow_info = (x, y, 24, 7)")
	var u: Dictionary = p.char_uniforms()
	_check(u.has("char_info") and u.has("char_anim") and u["char_info"] == p.char_info() and u["char_anim"] == p.char_anim(), "char_uniforms() returns both keys")
	p.free()

	# walking on land: bob_px and walk_phase flow into char_anim
	p = _new_player()
	p.step(DT, {"right": true}, core)
	_check(_approx(p.char_anim().y, p.walk_phase, 1e-5) and p.bob_px == 0.0, "walk tick 1: char_anim.y ~ walk_phase and bob_px 0 (sin(2*0.158) ~ 0.31 rounds to 0)")
	p.step(DT, {"right": true}, core)
	_check(_approx(p.bob_px, 1.0), "walk tick 2: bob_px = round(|sin(2*walk_phase)|) = 1 (got %.1f)" % p.bob_px)
	_check(p.char_anim().x == p.bob_px, "char_anim.x == bob_px")
	p.free()

	# wading: in_water 1, wade_depth passes through; shadow stays on
	core = FakeCore.new(0.08)
	p = _new_player()
	p.step(DT, {"right": true}, core)
	_check(p.char_info().z == 1.0, "wading: char_info.z == 1")
	_check(_approx(p.char_anim().w, 0.08), "wading: char_anim.w == wade_depth (0.08)")
	_check(p.char_info().w == 3.0, "wading: facing still in char_info.w")
	_check(p.shadow_info() == Vector4(p.pos.x, p.pos.y, 24.0, 7.0), "wading: shadow_info unchanged (24, 7)")
	_check(p.wading == true and p.swimming == false, "wading flags: wading true, swimming false")
	p.free()

	# deep water idle: bob follows sin(swim_phase) > 0.35, shadow off
	core = FakeCore.new(0.60)
	p = _new_player()
	for i in range(12):
		p.step(DT, {}, core)
	_check(_approx(p.swim_phase, 12.0 * 2.1 * DT, 1e-5), "treading swim_phase after 12 ticks = 0.42")
	_check(p.bob_px == 1.0, "treading: bob_px 1 once sin(swim_phase) > 0.35 (got %.1f)" % p.bob_px)
	_check(p.char_info().z == 1.0 and _approx(p.char_anim().w, 0.60), "swimming: in_water 1, wade_depth 0.60")
	_check(p.shadow_info() == Vector4(100.0, 120.0, 0.0, 0.0), "swimming: shadow_info (x, y, 0, 0) -> cast shadow disabled")
	_check(p.swimming == true and p.wading == false, "swimming flags: swimming true, wading false")
	p.free()

	# jump height flows into char_anim.z (wading/air not in water above 2.0)
	core = FakeCore.new(0.0)
	p = _new_player()
	p.step(DT, {"jump": true}, core)
	_check(_approx(p.char_anim().z, p.jump_z, 1e-5) and p.jump_z > 0.0, "char_anim.z == jump_z while airborne")
	_check(p.char_info().z == 0.0, "dry jump: in_water stays 0")
	p.free()


# --- 8. scene revision ------------------------------------------------------------------
func _test_scene_revision() -> void:
	print("[8] scene revision teleport")
	var core := SceneCore.new()
	core.rev = 1
	core.kind = 2
	var p = _new_player(Vector2(50.0, 60.0))
	p.scene_revision = -1
	p.jump_z = 5.0
	p.jump_vel = -10.0
	p.step(DT, {}, core)
	_check(p.pos == Vector2(216.0, 82.0) and p.prev_pos == Vector2(216.0, 82.0), "revision change teleports to Beach start (216, 82)")
	_check(p.jump_z == 0.0 and p.jump_vel == 0.0, "revision change clears jump_z / jump_vel")
	# same revision: no teleport, state survives
	p.pos = Vector2(60.0, 60.0)
	p.prev_pos = p.pos
	p.swimming = false
	p.step(DT, {}, core)
	_check(p.pos == Vector2(60.0, 60.0), "same revision does not teleport")
	p.jump_z = 5.0
	p.swim_phase = 1.0
	p.scene_revision = 1
	core.rev = 2
	core.kind = 3
	p.step(DT, {}, core)
	_check(p.pos == Vector2(240.0, 236.0), "revision bump to scene 3 teleports to Pond start (240, 236)")
	_check(p.jump_z == 0.0 and p.swim_phase == 0.0, "scene change clears jump_z and swim_phase")
	p.free()

	# binding a core arms the check
	var q = _new_player(Vector2(10.0, 10.0))
	var scene := SceneCore.new()
	scene.kind = 5
	scene.rev = 7
	q.bind_core(scene)
	q.step(DT, {})
	_check(q.pos == Vector2(240.0, 208.0), "bind_core + step follows scene 5 to Ocean start (240, 208)")
	q.free()

	# a core without revision()/scene_kind() never teleports, and without injection methods
	# step() still works (duck-typed minimum)
	var minimal := MinimalCore.new()
	var m = _new_player(Vector2(10.0, 10.0))
	m.step(DT, {"right": true}, minimal)
	_check(_approx(m.pos.x, 10.0 + 68.0 * DT), "minimal core (wading_depth + can_player_enter only) works")
	m.free()


class MinimalCore:
	extends RefCounted

	func wading_depth(_x: float, _y: float) -> float:
		return 0.0

	func can_player_enter(_x: float, _y: float) -> bool:
		return true


# --- 9. pixel parity --------------------------------------------------------------------
const POSE_REFERENCE := [
	# name, facing, walk_phase, swim_phase, wading, swimming, wade_depth, airborne, elapsed, sha256 (from src/player.rs)
	["dry_idle_down", 0, 0.0, 0.0, false, false, 0.0, false, 0.0, "923e88c818f1d80bc1c59257f900ddb531f45ae3a935c691eb95004bf8b99254"],
	["dry_idle_up", 1, 0.0, 0.0, false, false, 0.0, false, 0.0, "34c552ef99adc16c413891d486f99e0b14cdd38c637e469f1ac80df01d259a9c"],
	["dry_idle_left", 2, 0.0, 0.0, false, false, 0.0, false, 0.0, "ac20d5851fb8428e9cf01e11458c940a97e69b5d4afb1ea3e558b51b82771f15"],
	["dry_idle_right", 3, 0.0, 0.0, false, false, 0.0, false, 0.0, "a52914f8d68b20ab37b2dfaaf3d21954aa83283b711fac190ec5ac5089c1897f"],
	["dry_walk_down_a", 0, 1.0, 0.0, false, false, 0.0, false, 0.2, "05a13cf62b30042681287830b0f5dd2d6ebcf8b73884158b119d0d80ae3ea8e1"],
	["dry_walk_down_b", 0, 2.4, 0.0, false, false, 0.0, false, 0.37, "cded0b192f7795d657267393bad65fd8fe654393b754cace94943f41e4b27633"],
	["dry_walk_right", 3, 1.6, 0.0, false, false, 0.0, false, 1.13, "7391b586c75cc6ec26e3fd599e999c164a6856c33ac9f6f49a4c04c7e9db39ba"],
	["dry_sprint_left", 2, 4.2, 0.0, false, false, 0.0, false, 2.71, "4082cdf0d336565fb2499c1b62602c8a1ad79bd75a9b6fbf5eb128b8792e8ba0"],
	["dry_walk_up", 1, 3.3, 0.0, false, false, 0.0, false, 0.55, "7fbafc51c35c2c151ed93636070618b001d6839a951df5d2bdce4a32898cd403"],
	["jump_down", 0, 2.0, 0.0, false, false, 0.0, true, 0.8, "67dfd1c05cb625af14726e8419f038b63c8d694691fefe2d0c8bc96ec5d7d7f4"],
	["jump_left_air", 2, 0.0, 0.0, false, false, 0.0, true, 1.4, "a9ff75fd719465f563917f14df99f7c5efab865d6e134d65d43657b769e8da47"],
	["ankle_down", 0, 1.0, 0.0, true, false, 0.08, false, 0.2, "31270b40c2d9f055f72f071f26c3dcb9e90dbbd8d53e81f15426e39efece7d5f"],
	["ankle_right_walk", 3, 2.2, 0.0, true, false, 0.10, false, 0.93, "23433e2220d01c19385d13842d165d06ad5b3061c78f780815c933e7e5951def"],
	["knee_down", 0, 1.0, 0.0, true, false, 0.20, false, 0.4, "f42a67b356f5f64e396aaf7b57334543091a876652d5cb515fcb475746f0c63f"],
	["waist_down", 0, 1.0, 0.0, true, false, 0.32, false, 0.4, "ded68fa526beaf2b66042cc8f92332bfefef84d8049bbf38d39060dc639627ad"],
	["waist_left", 2, 1.7, 0.0, true, false, 0.35, false, 1.65, "94f325a60614f9f7aa12dabb10aa6e8dfcda3b0308429b43a5c78184813fb97c"],
	["waist_up", 1, 0.0, 0.0, true, false, 0.30, false, 2.2, "52da727ca137ae7b983a04cd9d1e473eb524ec2f7de8740c56688679587287aa"],
	["swim_down", 0, 1.0, 1.2, false, true, 0.75, false, 0.6, "601cf570af7d63c67f1b163d5850e8985e9b634131b967bb1b2e95ba338f7d6b"],
	["swim_down_idle", 0, 0.0, 0.0, false, true, 0.70, false, 0.0, "d36bcea12cea291b6ccd4790b3104ec27fb19480200977b3d60cf65e1691e6ca"],
	["swim_up", 1, 1.0, 2.0, false, true, 0.68, false, 1.0, "2bfadfa34b4d78e05fc82ab23809b873881ffbaa78e5db53433b39c37e567a94"],
	["swim_left", 2, 1.5, 2.0, false, true, 0.68, false, 1.0, "cf1498211ef09389be222632d4f681344c558d1b574339c745178a544acfeca1"],
	["swim_right", 3, 1.5, 2.0, false, true, 0.68, false, 1.0, "1387c378d0d880d45d88a7e5a7786bc819df39b22e467ea8ce2e00beb4bc47cf"],
	["swim_air_down", 0, 1.0, 1.2, false, true, 0.75, true, 0.6, "67dfd1c05cb625af14726e8419f038b63c8d694691fefe2d0c8bc96ec5d7d7f4"],
]


func _test_pixels() -> void:
	print("[9] pixel parity (draw_character_pixels vs src/player.rs)")
	var all_match: bool = true
	for pose in POSE_REFERENCE:
		var bytes: PackedByteArray = PlayerScript.draw_character_pixels(
			int(pose[1]), float(pose[2]), float(pose[3]), bool(pose[4]), bool(pose[5]),
			float(pose[6]), bool(pose[7]), float(pose[8]))
		if bytes.size() != 20 * 28 * 4:
			all_match = false
			_check(false, "pose %s: buffer size %d" % [pose[0], bytes.size()])
			continue
		if _sha256(bytes) != str(pose[9]):
			all_match = false
			_check(false, "pose %s: pixels differ from the Rust reference (sha %s)" % [pose[0], _sha256(bytes)])
	_check(all_match, "all %d reference poses match the Rust draw_character_pixels byte-for-byte (SHA-256)" % POSE_REFERENCE.size())

	# Non-transparent bounds and sample pixels measured from the Rust reference buffers
	# for a few representative poses (dry idle, ankle / knee wading, waist-left, swimming,
	# airborne). [name, params, bounds x0,x1,y0,y1, [[x,y,[r,g,b,a]], ...]]
	var samples := [
		["dry_idle_down", [0, 0.0, 0.0, false, false, 0.0, false, 0.0], [3, 16, 2, 26],
			[[10, 3, [110, 192, 108, 255]], [8, 11, [242, 202, 166, 255]], [10, 14, [66, 140, 86, 255]], [7, 24, [24, 28, 38, 255]]]],
		["ankle_down", [0, 1.0, 0.0, true, false, 0.08, false, 0.2], [3, 16, 1, 24],
			[[10, 3, [110, 192, 108, 255]], [8, 11, [66, 140, 86, 255]], [10, 14, [132, 82, 48, 255]], [7, 24, [0, 0, 0, 0]]]],
		["knee_down", [0, 1.0, 0.0, true, false, 0.20, false, 0.4], [3, 16, 2, 25],
			[[10, 14, [66, 140, 86, 255]], [7, 24, [51, 153, 160, 130]]]],
		["waist_left", [2, 1.7, 0.0, true, false, 0.35, false, 1.65], [3, 17, 4, 26],
			[[8, 11, [242, 202, 166, 255]], [7, 24, [26, 116, 155, 96]]]],
		["swim_down", [0, 1.0, 1.2, false, true, 0.75, false, 0.6], [0, 19, 7, 24],
			[[8, 11, [128, 80, 48, 255]], [10, 14, [242, 202, 166, 255]], [7, 24, [20, 56, 76, 56]]]],
		["swim_up", [1, 1.0, 2.0, false, true, 0.68, false, 1.0], [0, 19, 7, 24],
			[[8, 11, [110, 192, 108, 255]], [10, 14, [38, 92, 62, 255]], [7, 24, [26, 84, 115, 56]]]],
		["jump_down", [0, 2.0, 0.0, false, false, 0.0, true, 0.8], [3, 16, 2, 24],
			[[10, 3, [110, 192, 108, 255]], [7, 24, [0, 0, 0, 0]]]],
	]
	for sm in samples:
		var pr: Array = sm[1]
		var bb: PackedByteArray = PlayerScript.draw_character_pixels(pr[0], pr[1], pr[2], pr[3], pr[4], pr[5], pr[6], pr[7])
		var bounds: Array = _alpha_bounds(bb)
		_check(bounds == sm[2], "%s non-transparent bounds == x %d..%d, y %d..%d (got %s)" % [sm[0], sm[2][0], sm[2][1], sm[2][2], sm[2][3], str(bounds)])
		var px_ok: bool = true
		for sp in sm[3]:
			var got_px: Array = _px(bb, int(sp[0]), int(sp[1]))
			if got_px != sp[2]:
				px_ok = false
				_check(false, "%s sample pixel (%d,%d) == %s (got %s)" % [sm[0], int(sp[0]), int(sp[1]), str(sp[2]), str(got_px)])
		_check(px_ok, "%s sample pixels match the Rust reference (incl. translucent submerged rows)" % sm[0])

	# ported expectations from src/player.rs tests::wade_and_swim_sprite_rendering_all_facings
	var P = PlayerScript
	var dry: PackedByteArray = P.draw_character_pixels(0, 0.0, 0.0, false, false, 0.0, false, 0.0)
	var ankle: PackedByteArray = P.draw_character_pixels(0, 1.0, 0.0, true, false, 0.08, false, 0.2)
	var waist: PackedByteArray = P.draw_character_pixels(0, 1.0, 0.0, true, false, 0.32, false, 0.4)
	var swim: PackedByteArray = P.draw_character_pixels(0, 1.0, 1.2, false, true, 0.75, false, 0.6)
	_check(dry != ankle, "dry sprite differs from ankle-deep sprite")
	_check(ankle != waist, "ankle-deep sprite differs from waist-deep sprite")
	_check(waist != swim, "waist-deep sprite differs from swimming sprite")
	var translucent: int = 0
	var visible: int = 0
	for i in range(0, swim.size(), 4):
		if swim[i + 3] > 0:
			visible += 1
			if swim[i + 3] < 200:
				translucent += 1
	_check(translucent > 10, "swimming sprite has >10 translucent submerged pixels (got %d)" % translucent)
	_check(visible > 100, "swimming sprite has a visible body (got %d non-transparent px)" % visible)

	for f in range(4):
		var b: PackedByteArray = P.draw_character_pixels(f, 1.5, 2.0, false, true, 0.68, false, 1.0)
		var opaque: int = 0
		for i in range(3, b.size(), 4):
			if b[i] == 255:
				opaque += 1
		_check(opaque > 50, "facing %d renders opaque pixels while swimming (got %d)" % [f, opaque])
	for f in range(4):
		var b2: PackedByteArray = P.draw_character_pixels(f, 1.5, 2.0, true, false, 0.34, false, 1.0)
		var opaque2: int = 0
		for i in range(3, b2.size(), 4):
			if b2[i] == 255:
				opaque2 += 1
		_check(opaque2 > 50, "facing %d renders opaque pixels in waist-deep wading (got %d)" % [f, opaque2])

	# all four idle facings are visually distinct
	var seen_idle: Array = []
	for f in range(4):
		seen_idle.append(P.draw_character_pixels(f, 0.0, 0.0, false, false, 0.0, false, 0.0))
	_check(seen_idle[0] != seen_idle[1] and seen_idle[1] != seen_idle[2] and seen_idle[2] != seen_idle[3] and seen_idle[0] != seen_idle[3], "four idle facings produce distinct sprites")

	# bounds: every set pixel stays inside the 20x28 cell (the top row is empty in all poses)
	# and the boots/hood rows are used.
	var used_rows := {}
	for y in range(28):
		for x in range(20):
			if dry[(y * 20 + x) * 4 + 3] > 0:
				used_rows[y] = true
	_check(used_rows.has(25) and used_rows.has(26), "grounded sprite paints its contact-shadow rows 25/26")


# --- 10. shadow frames ------------------------------------------------------------------
func _test_shadow_frames() -> void:
	print("[10] shadow frames")
	var expected := [[18, 6], [14, 5], [10, 4]]
	for level in range(3):
		var bytes: PackedByteArray = PlayerArt.shadow_frame(level)
		var w: int = expected[level][0]
		var h: int = expected[level][1]
		_check(bytes.size() == w * h * 4, "shadow_frame(%d) is %dx%d RGBA" % [level, w, h])
		var any_visible: bool = false
		var soft_ok: bool = true
		var visible: int = 0
		for i in range(0, bytes.size(), 4):
			var a: int = bytes[i + 3]
			if a > 0:
				any_visible = true
				visible += 1
				if not (a < 255 and bytes[i] < 40 and bytes[i + 1] < 40 and bytes[i + 2] < 40):
					soft_ok = false
		_check(any_visible and visible > 20, "shadow_frame(%d) has >20 visible pixels (got %d)" % [level, visible])
		_check(soft_ok, "shadow_frame(%d) is soft dark alpha-only art (alpha 0..104, RGB < 40)" % level)
	# pixel values of the inner band and the RGB
	var s0: PackedByteArray = PlayerArt.shadow_frame(0)
	var alphas := {}
	for i in range(3, s0.size(), 4):
		alphas[s0[i]] = true
	_check(alphas.has(0) and alphas.has(104), "shadow bands use alpha 0 and 104 (got %s)" % [alphas.keys()])
	var first_visible_rgb: Array = []
	for i in range(0, s0.size(), 4):
		if s0[i + 3] > 0:
			first_visible_rgb = [s0[i], s0[i + 1], s0[i + 2]]
			break
	_check(first_visible_rgb == [12, 18, 28], "shadow RGB is [12, 18, 28] (got %s)" % [first_visible_rgb])

	# baked golden PNGs (reference-parity dump) must equal the procedural port
	if FileAccess.file_exists(GOLDEN_SHADOW_DIR + "/shadow_0.png"):
		for level in range(3):
			var path: String = "%s/shadow_%d.png" % [GOLDEN_SHADOW_DIR, level]
			var img := Image.new()
			var err: int = img.load_png_from_buffer(FileAccess.get_file_as_bytes(path))
			_check(err == OK, "golden %s loads" % path.get_file())
			if err == OK:
				_check(img.get_size() == Vector2i(expected[level][0], expected[level][1]), "golden shadow_%d.png is %dx%d" % [level, expected[level][0], expected[level][1]])
				_check(img.get_data() == PlayerArt.shadow_frame(level), "golden shadow_%d.png pixels == procedural shadow_frame(%d)" % [level, level])
	else:
		_check(true, "golden shadow PNGs absent (optional): procedural shadow frames used")

	# shadow_textures() gives three textures of the right sizes
	var textures: Array = PlayerArt.shadow_textures()
	_check(textures.size() == 3, "shadow_textures() returns 3 textures")
	var sizes_ok: bool = textures.size() == 3
	for level in range(textures.size()):
		if textures[level] == null or textures[level].get_size() != Vector2(expected[level][0], expected[level][1]):
			sizes_ok = false
	_check(sizes_ok, "shadow textures are 18x6, 14x5, 10x4")


# --- 11. node visuals -------------------------------------------------------------------
func _test_node_visuals() -> void:
	print("[11] node visuals")
	var core := FakeCore.new(0.0)
	var p = PlayerScript.new()
	p.auto_step = false
	root.add_child(p)
	await process_frame

	_check(p.sprite != null and p.shadow_sprite != null, "_ready() creates Sprite and Shadow children")
	_check(p.get_node_or_null("Sprite") == p.sprite and p.get_node_or_null("Shadow") == p.shadow_sprite, "children are named Sprite and Shadow")
	_check(p.shadow_sprite.get_index() < p.sprite.get_index(), "Shadow draws below Sprite (lower child index)")
	_check(p.sprite.texture.get_size() == Vector2(20, 28), "sprite texture is 20x28")
	_check(p.shadow_sprite.texture.get_size() == Vector2(18, 6), "grounded shadow texture is 18x6")
	_check(p.sprite.texture_filter == CanvasItem.TEXTURE_FILTER_NEAREST and p.shadow_sprite.texture_filter == CanvasItem.TEXTURE_FILTER_NEAREST, "both sprites use nearest filtering")

	# reset + snapping: node at round(pos); sprite centre (round(x), round(y) - 14 - round(jump_z))
	p.reset(Vector2(100.4, 120.6))
	_check(p.position == Vector2(100.0, 121.0), "reset snaps node.position to (round(x), round(y)) = (100, 121) (got %s)" % p.position)
	_check(p.sprite.position == Vector2(0.0, -14.0), "grounded sprite sits 14 px above the feet (got %s)" % p.sprite.position)
	_check(p.shadow_sprite.position == Vector2(0.0, 1.0), "shadow centre is 1 px below the feet (got %s)" % p.shadow_sprite.position)
	_check(p.shadow_sprite.visible == true, "grounded shadow is visible")
	var expected_bytes: PackedByteArray = PlayerScript.draw_character_pixels(p.facing, 0.0, 0.0, false, false, 0.0, false, p.elapsed)
	_check(p.sprite_pixels() == expected_bytes, "uploaded sprite pixels == draw_character_pixels(idle)")
	_check(p._sprite_img.get_data() == expected_bytes, "ImageTexture source image holds the same pixels")

	# stepping updates node position and texture
	p.step(DT, {"right": true}, core)
	_check(p.position == Vector2(round(p.pos.x), round(p.pos.y)), "after step: node.position == (round(pos.x), round(pos.y))")
	_check(p.sprite.position == Vector2(0.0, -14.0), "no jump: sprite offset stays (0, -14)")
	_check(p.sprite_pixels() == PlayerScript.draw_character_pixels(p.facing, p.walk_phase, p.swim_phase, p.wading, p.swimming, p.wade_depth, p.jump_z > 0.8, p.elapsed), "after step: uploaded pixels == draw_character_pixels(current state)")
	p.step(DT, {"right": true}, core)
	var exp2: PackedByteArray = PlayerScript.draw_character_pixels(p.facing, p.walk_phase, p.swim_phase, p.wading, p.swimming, p.wade_depth, p.jump_z > 0.8, p.elapsed)
	_check(p.sprite_pixels() == exp2, "walk tick 2: pixels follow the walk phase (bob pixel)")

	# jump: shadow swaps 18x6 -> 14x5 -> 10x4 -> 18x6 and the sprite lifts by round(jump_z)
	var seen_sizes := {}
	p.step(DT, {"jump": true}, core)
	var max_z: float = 0.0
	for i in range(70):
		if i > 0:
			p.step(DT, {}, core)
		max_z = maxf(max_z, p.jump_z)
		seen_sizes[p.shadow_sprite.texture.get_size()] = true
		if p.jump_z > 0.0:
			if p.shadow_sprite.position != Vector2(0.0, 1.0):
				_check(false, "shadow stays glued to the ground while jumping (got %s)" % p.shadow_sprite.position)
				break
			if p.sprite.position != Vector2(0.0, -float(round(p.jump_z)) - 14.0):
				_check(false, "sprite centre lift == round(jump_z) + 14 (got %s at jump_z %.3f)" % [p.sprite.position, p.jump_z])
				break
		if p.jump_z == 0.0 and i > 5:
			break
	_check(seen_sizes.has(Vector2(18, 6)) and seen_sizes.has(Vector2(14, 5)) and seen_sizes.has(Vector2(10, 4)), "jump cycles the shadow through 18x6, 14x5 and 10x4 (seen %s)" % [seen_sizes.keys()])
	_check(p.jump_z == 0.0 and p.shadow_sprite.texture.get_size() == Vector2(18, 6), "after landing the grounded 18x6 shadow is back")
	_check(p.sprite.position == Vector2(0.0, -14.0) and p.position == Vector2(round(p.pos.x), round(p.pos.y)), "after landing sprite and node are grounded again")

	# deep water: shadow hidden, sprite still drawn
	p.reset(Vector2(100.0, 120.0))
	_steps(p, FakeCore.new(0.60), {}, 3)
	_check(p.shadow_sprite.visible == false, "in deep water (swimming) the contact shadow is hidden")
	_check(p.sprite.visible == true and p.sprite_pixels() == PlayerScript.draw_character_pixels(p.facing, p.walk_phase, p.swim_phase, p.wading, p.swimming, p.wade_depth, p.jump_z > 0.8, p.elapsed), "swimming sprite pixels are the swimmer pose")
	_check(p.shadow_info().z == 0.0, "shadow_info disables the cast shadow while swimming")

	# shallow water: shadow visible and wading pose drawn
	p.reset(Vector2(100.0, 120.0))
	_steps(p, FakeCore.new(0.08), {}, 3)
	_check(p.shadow_sprite.visible == true and p.shadow_sprite.texture.get_size() == Vector2(18, 6), "wading keeps the grounded shadow visible")
	_check(p.sprite_pixels() == PlayerScript.draw_character_pixels(p.facing, p.walk_phase, p.swim_phase, p.wading, p.swimming, p.wade_depth, p.jump_z > 0.8, p.elapsed), "wading sprite pixels == draw_character_pixels(wading state)")

	# flat-land fallback: no core -> walks on dry ground
	p.reset(Vector2(100.0, 120.0))
	p.water_core = null
	p.step(DT, {"right": true})
	_check(_approx(p.pos.x, 100.0 + 68.0 * DT), "step() without a core falls back to flat land")
	p.free()


# --- 12. pack atlas manifest ------------------------------------------------------------
func _test_pack_atlas() -> void:
	print("[12] player_art.gd pack atlas loader (8-dir world art)")
	if not FileAccess.file_exists(GOLDEN_MANIFEST):
		_check(true, "golden pack manifest absent (optional, world phase): loader skipped")
		return
	var m: Dictionary = PlayerArt.load_manifest()
	_check(not m.is_empty(), "load_manifest() parses %s" % GOLDEN_MANIFEST)
	if m.is_empty():
		return
	_check(str(m.get("schema", "")) == "pixel_water_sim.player_golden/v1", "manifest schema is pixel_water_sim.player_golden/v1")
	_check(PlayerArt.cell_size(m) == Vector2i(20, 32), "cell size 20x32")
	var grid: Dictionary = PlayerArt.atlas_grid(m)
	_check(int(grid["cols"]) == 6 and int(grid["rows"]) == 104, "atlas grid 6 cols x 104 rows (got %dx%d)" % [grid["cols"], grid["rows"]])
	var anims: Array = PlayerArt.anims_list(m)
	_check(anims.size() == 13, "13 clips (got %d)" % anims.size())
	var names: Array = []
	for a in anims:
		names.append(a["name"])
	_check(names == PlayerArt.ANIM_NAMES, "clip order matches PlayerAnim::ALL (got %s)" % [names])
	_check(PlayerArt.clip_frames(m, "Idle") == 4 and PlayerArt.clip_frames(m, "Walk") == 6 and PlayerArt.clip_frames(m, "Run") == 6, "frame counts: Idle 4, Walk 6, Run 6")
	_check(PlayerArt.clip_frames(m, "JumpRise") == 1 and PlayerArt.clip_frames(m, "JumpApex") == 1 and PlayerArt.clip_frames(m, "Swim") == 6, "frame counts: JumpRise 1, JumpApex 1, Swim 6")
	_check(PlayerArt.frame_region(m, "Idle", 0, 0) == Rect2(0, 0, 20, 32), "region Idle/0/down/0 = (0,0,20,32)")
	_check(PlayerArt.frame_region(m, "Walk", 6, 5) == Rect2(100, 960, 20, 32), "region Walk/right/frame 5 = x 100, row 3*8+6=30 -> y 960")
	_check(PlayerArt.frame_region(m, "Swim", 7, 5) == Rect2(100, 3296, 20, 32), "region Swim/down_right/frame 5 = x 100, row 12*8+7=103 -> y 3296")
	_check(PlayerArt.frame_region(m, "Walk", 0, 6) == Rect2(0, 768, 20, 32), "frame index wraps modulo the clip's frame count (Walk frame 6 -> 0)")
	var tex: ImageTexture = PlayerArt.atlas_texture(m)
	_check(tex != null and tex.get_size() == Vector2(120, 3328), "atlas.png loads as 120x3328")
	if tex != null:
		var img: Image = tex.get_image()
		var idle0: PackedByteArray = img.get_region(Rect2i(0, 0, 20, 32)).get_data()
		var f := FileAccess.open("res://tests/golden/player/frames/idle/down_0.png", FileAccess.READ)
		if f != null:
			var single := Image.new()
			single.load_png_from_buffer(f.get_buffer(f.get_length()))
			f.close()
			_check(idle0 == single.get_data(), "atlas cell (0,0) == frames/idle/down_0.png")
		# unused cells (Idle cols 4-5) are transparent
		var unused: PackedByteArray = img.get_region(Rect2i(80, 0, 20, 32)).get_data()
		var unused_clear: bool = true
		for i in range(3, unused.size(), 4):
			if unused[i] != 0:
				unused_clear = false
		_check(unused_clear, "unused atlas cells (Idle col 4) are fully transparent")

	# tolerant with a hand-written minimal manifest (dict anims, no atlas block)
	var minimal := {
		"cell": [20, 32],
		"anims": {
			"Idle": {"index": 0, "frames": 4},
			"Walk": {"index": 3, "frames": 6},
		},
	}
	_check(PlayerArt.cell_size(minimal) == Vector2i(20, 32), "tolerant: 'cell' list parsed")
	_check(PlayerArt.anims_list(minimal).size() == 2, "tolerant: anims dict normalised to 2 clips")
	_check(PlayerArt.frame_region(minimal, "Walk", 2, 1) == Rect2(20, 832, 20, 32), "tolerant: region from a minimal manifest (row 3*8+2=26 -> y 832)")
	_check(PlayerArt.frame_region(minimal, "Nope", 0, 0) == Rect2(), "tolerant: unknown clip -> empty Rect2")
	_check(PlayerArt.load_manifest("res://does/not/exist.json").is_empty(), "tolerant: missing manifest path -> {}")
