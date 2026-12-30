extends SceneTree
## Headless tests for the open-world explorer port (scripts/world_player.gd +
## scripts/world_camera.gd). Run from the repository root:
##     godot --headless --path godot --script res://tests/test_world_player.gd
## Exit code 0 = every check passed, 1 = at least one failed.
##
## Covers:
##   1. swim rules (thresholds, speed, hop power, wade rows, tint, current) — port of
##      src/smooth_terrain/swim.rs #[cfg(test)] tests
##   2. locomotion pure math (accel/brake, slope, gait hysteresis, air momentum, stride,
##      steering fan) — port of src/smooth_terrain/locomotion.rs #[cfg(test)] tests
##   3. Animator — ALL 18 #[cfg(test)] tests of src/smooth_terrain/anim.rs ported, covering
##      all 13 clips, plus the clip table
##   4. WorldPlayer ground movement (walk/run, diagonal, slope, walls, sliding, skid)
##   5. WorldPlayer hop / landing / cliff fall arcs / hop-off-ledge protection
##   6. WorldPlayer water: posture, depths, wade/swim, damped hops, deep-water touchdown,
##      current drift, locked input
##   7. WorldCore contract: move_explorer orchestration (direct / fan / drops / allow_fall),
##      outcome normalisation, solid_blocked hook, minimal cores
##   8. Atlas regions (312 cells), sprite snapping, wade crop, submerged tint, shadow
##   9. WorldCamera: all 9 #[cfg(test)] tests of camera.rs ported + CameraRig zoom/follow
##      + player->camera integration + apply_to / world<->view mapping

const WP := preload("res://scripts/world_player.gd")
const WC := preload("res://scripts/world_camera.gd")
const PlayerArt := preload("res://scripts/player_art.gd")

const DT: float = 1.0 / 60.0
const EPS: float = 1e-3

var _passed: int = 0
var _failed: int = 0
var _owned_players: Array = []


# ======================================================================================
# Fakes (duck-typed world cores)
# ======================================================================================
class FakeCore:
	extends RefCounted
	## Configurable core: every optional hook is present (with a neutral default).

	var height_fn: Callable = Callable()
	var water_fn: Callable = Callable()
	var cliff_fn: Callable = Callable()
	var biome_fn: Callable = Callable()
	var flow_fn: Callable = Callable()
	var solid_fn: Callable = Callable()

	func height_at(x: float, y: float) -> float:
		if height_fn.is_valid():
			return float(height_fn.call(x, y))
		return 0.0

	func water_depth_at(x: float, y: float) -> float:
		if water_fn.is_valid():
			return float(water_fn.call(x, y))
		return 0.0

	func is_cliff_at(x: float, y: float) -> bool:
		if cliff_fn.is_valid():
			return bool(cliff_fn.call(x, y))
		return false

	func biome_at(x: float, y: float) -> int:
		if biome_fn.is_valid():
			return int(biome_fn.call(x, y))
		return 0

	func water_flow_at(x: float, y: float) -> Vector3:
		if flow_fn.is_valid():
			return flow_fn.call(x, y)
		return Vector3.ZERO

	func solid_blocked(x0: float, y0: float, x1: float, y1: float) -> bool:
		if solid_fn.is_valid():
			return bool(solid_fn.call(x0, y0, x1, y1))
		return false


class MinCore:
	extends RefCounted
	## Bare core: only height_at (no water, no cliffs, no move_explorer).

	func height_at(_x: float, _y: float) -> float:
		return 0.0


class MoveCore:
	extends RefCounted
	## Core exposing move_explorer() with scripted behaviour (WorldCore contract shape).

	var calls: Array = []
	var mode: String = "full"       # full | partial | drop | zero
	var drop_x: float = 1000.0

	func height_at(_x: float, _y: float) -> float:
		return 0.0

	func water_depth_at(_x: float, _y: float) -> float:
		return 0.0

	func is_cliff_at(_x: float, _y: float) -> bool:
		return false

	func biome_at(_x: float, _y: float) -> int:
		return 0

	func move_explorer(x: float, y: float, dx: float, dy: float, opts) -> Dictionary:
		calls.append({"x": x, "y": y, "dx": dx, "dy": dy, "opts": opts})
		if mode == "full":
			return {"x": x + dx, "y": y + dy, "blocked": false, "drop": null}
		if mode == "partial":
			return {"x": x + dx * 0.5, "y": y + dy * 0.5, "blocked": false, "drop": null}
		if mode == "drop":
			if x + dx >= drop_x:
				return {"x": drop_x - 0.5, "y": y, "blocked": false,
					"drop": {"from": Vector2(x, y), "landing": Vector2(drop_x + 2.0, y)}}
			return {"x": x + dx, "y": y + dy, "blocked": false, "drop": null}
		return {"x": x, "y": y, "blocked": true, "drop": null}


# ======================================================================================
# Terrain helpers
# ======================================================================================
func _flat_core() -> FakeCore:
	var c := FakeCore.new()
	c.cliff_fn = func(_x: float, _y: float) -> bool: return false
	return c


func _water_core(depth_fn: Callable) -> FakeCore:
	var c := FakeCore.new()
	c.water_fn = depth_fn
	c.cliff_fn = func(_x: float, _y: float) -> bool: return false
	return c


## Walkable ramp rising north (towards -y): z = slope * max(0, ramp_from_y - y).
func _ramp_core(slope: float, ramp_from_y: float) -> FakeCore:
	var c := FakeCore.new()
	c.height_fn = func(_x: float, y: float) -> float:
		return slope * maxf(0.0, ramp_from_y - y)
	c.cliff_fn = func(_x: float, _y: float) -> bool: return false
	return c


## Plateau (z = 30) for x <= 59.5, 1 px linear face down to z = 0 at x >= 60.5.
func _cliff_z(x: float) -> float:
	if x <= 59.5:
		return 30.0
	if x >= 60.5:
		return 0.0
	return 30.0 * (60.5 - x)


func _cliff_core() -> FakeCore:
	var c := FakeCore.new()
	c.height_fn = func(x: float, _y: float) -> float: return _cliff_z(x)
	# Synthetic-field wall predicate (crate default): gradient magnitude > 1.15.
	c.cliff_fn = func(x: float, _y: float) -> bool:
		var e: float = 0.25
		var gx: float = (_cliff_z(x + e) - _cliff_z(x - e)) / (2.0 * e)
		return absf(gx) > 1.15
	return c


# ======================================================================================
# Harness
# ======================================================================================
func _initialize() -> void:
	await _run()
	print("WORLD PLAYER TEST: %d passed, %d failed" % [_passed, _failed])
	quit(1 if _failed > 0 else 0)


func _run() -> void:
	_test_swim_rules()
	_test_locomotion()
	_test_animator()
	_test_player_ground()
	_test_player_hop_fall()
	_test_player_water()
	_test_core_contract()
	_test_visuals()
	_test_camera()
	_test_real_world_core()
	# free every WorldPlayer the tests created (children, sprites, shadow textures)
	for p in _owned_players:
		if is_instance_valid(p):
			p.free()
	_owned_players.clear()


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


func _new_player(start: Vector2 = Vector2(100.0, 100.0), core = null):
	var p = WP.new()
	p.auto_step = false
	p.reset(start)
	if core != null:
		p.setup(core)
	_owned_players.append(p)
	return p


func _steps(p, core, input: Dictionary, count: int, dt: float = DT) -> Dictionary:
	var f: Dictionary = {}
	for _i in range(count):
		f = p.step(dt, input, core)
	return f


func _fx_kinds(p) -> Array:
	var out: Array = []
	for e in p.last_fx_events:
		out.append(e["kind"])
	return out


# ======================================================================================
# [1] Swim rules — port of src/smooth_terrain/swim.rs tests
# ======================================================================================
func _test_swim_rules() -> void:
	print("[1] swim rules (swim.rs thresholds, speed, hop power, wade rows, tint, current)")

	# posture_thresholds_match_the_water_depth_bands
	_check(WP.posture_from_depth(0.0) == WP.DRY, "depth 0.0 is Dry")
	_check(WP.posture_from_depth(0.02) == WP.DRY, "depth 0.02 is Dry")
	_check(WP.posture_from_depth(0.021) == WP.ANKLE, "depth 0.021 is Ankle")
	_check(WP.posture_from_depth(WP.WADE_ANKLE_MAX) == WP.ANKLE, "depth 0.14 is Ankle")
	_check(WP.posture_from_depth(0.141) == WP.KNEE, "depth 0.141 is Knee")
	_check(WP.posture_from_depth(WP.WADE_KNEE_MAX) == WP.KNEE, "depth 0.25 is Knee")
	_check(WP.posture_from_depth(0.251) == WP.WAIST, "depth 0.251 is Waist")
	_check(WP.posture_from_depth(WP.SWIM_DEPTH) == WP.WAIST, "depth 0.36 is Waist")
	_check(WP.posture_from_depth(0.361) == WP.SWIM, "depth 0.361 is Swim")
	_check(WP.posture_from_depth(1.0) == WP.SWIM, "depth 1.0 is Swim")
	_check(WP.posture_from_depth(NAN) == WP.DRY, "NaN depth is Dry")
	_check(WP.posture_from_depth(-0.5) == WP.DRY, "negative depth is Dry")
	_check(_approx(WP.SWIM_DEPTH, 0.36), "SWIM_DEPTH = 0.36 (shader parity char_swim = char_depth > 0.36)")

	# posture_predicates_partition_the_water_states
	var names_ok := true
	var pred_ok := true
	for p in [WP.DRY, WP.ANKLE, WP.KNEE, WP.WAIST, WP.SWIM]:
		if WP.is_in_water(p) != (p != WP.DRY): pred_ok = false
		if WP.is_swimming_posture(p) != (p == WP.SWIM): pred_ok = false
		if WP.is_wading_posture(p) != (p == WP.ANKLE or p == WP.KNEE or p == WP.WAIST): pred_ok = false
		if WP.posture_name(p) == "": names_ok = false
	_check(pred_ok, "is_in_water / is_swimming / is_wading partition the postures")
	_check(names_ok, "every posture has a name")
	_check(WP.posture_name(WP.DRY) == "dry" and WP.posture_name(WP.ANKLE) == "ankle-deep"
		and WP.posture_name(WP.KNEE) == "knee-deep" and WP.posture_name(WP.WAIST) == "waist-deep"
		and WP.posture_name(WP.SWIM) == "swimming", "posture names match swim.rs")

	# speed_drops_with_depth_and_swimming_has_its_own_tier
	_check(WP.speed_multiplier(WP.DRY, 0.0) == 1.0, "dry speed x1.0")
	_check(WP.speed_multiplier(WP.ANKLE, 0.10) == 0.86, "ankle speed x0.86")
	_check(WP.speed_multiplier(WP.KNEE, 0.20) == 0.72, "knee speed x0.72")
	var waist_shallow: float = WP.speed_multiplier(WP.WAIST, 0.26)
	var waist_deep: float = WP.speed_multiplier(WP.WAIST, 0.36)
	_check(waist_shallow <= 0.66 + 1e-6 and waist_shallow > 0.60, "waist 0.26 speed just under 0.66 (got %.4f)" % waist_shallow)
	_check(waist_deep <= 0.56 + 1e-6 and waist_deep >= 0.55 - 1e-6, "waist 0.36 speed ~0.55 (got %.4f)" % waist_deep)
	_check(waist_shallow > waist_deep, "waist wading keeps slowing with depth")
	_check(WP.speed_multiplier(WP.SWIM, 0.60) == WP.SWIM_SPEED_MULT, "swim speed x0.68")
	_check(WP.speed_multiplier(WP.SWIM, 1.0) == WP.SWIM_SPEED_MULT, "deep swim keeps x0.68")
	_check(WP.speed_multiplier(WP.SWIM, 0.60) > waist_deep, "floating is faster than waist slogging")
	_check(WP.speed_multiplier(WP.SWIM, 0.60) < WP.speed_multiplier(WP.KNEE, 0.20), "swim slower than knee wading")
	_check(104.0 * WP.SWIM_SPEED_MULT > 68.0, "fast swim edges out a dry walk")

	# hop_power_fades_with_depth_and_stops_at_waist
	_check(WP.hop_velocity(78.0, 0.0) == 78.0, "dry hop velocity = 78")
	_check(_approx(WP.hop_velocity(78.0, 0.10), 78.0 * 0.85, 1e-4), "ankle hop = 78 x 0.85")
	_check(_approx(WP.hop_velocity(78.0, 0.20), 78.0 * 0.65, 1e-4), "knee hop = 78 x 0.65")
	_check(WP.hop_velocity(78.0, 0.30) == 0.0 and WP.hop_velocity(78.0, 0.50) == 0.0, "waist/swim hop = 0")
	_check(WP.can_hop(WP.DRY) and WP.can_hop(WP.ANKLE) and WP.can_hop(WP.KNEE), "hops allowed dry/ankle/knee")
	_check(not WP.can_hop(WP.WAIST) and not WP.can_hop(WP.SWIM), "hops refused at waist and deeper")
	var dry_apex: float = 78.0 * 78.0 / (2.0 * 250.0)
	var knee_apex: float = (78.0 * 0.65) * (78.0 * 0.65) / (2.0 * 250.0)
	_check(knee_apex < dry_apex * 0.5 and knee_apex > 0.0, "knee-deep hop apex < half the dry apex")

	# wade_submerge_rows_grow_with_depth_and_never_exceed_the_torso_cut
	_check(WP.wade_submerge_px(WP.DRY, 0.0) == 0, "dry wade rows 0")
	_check(WP.wade_submerge_px(WP.DRY, 0.02) == 0, "dry 0.02 wade rows 0")
	_check(WP.wade_submerge_px(WP.ANKLE, 0.03) == 1, "just inside the waterline hides one boot row")
	_check(WP.wade_submerge_px(WP.ANKLE, 0.14) == 4, "ankle 0.14 → 4 rows")
	_check(WP.wade_submerge_px(WP.KNEE, 0.25) == 7, "knee 0.25 → 7 rows")
	_check(WP.wade_submerge_px(WP.WAIST, 0.36) == 10, "waist 0.36 → 10 rows")
	var rows_ok := true
	for d in [0.03, 0.10, 0.14, 0.20, 0.25, 0.30, 0.36]:
		var rows: int = WP.wade_submerge_px(WP.posture_from_depth(d), d)
		if rows < 1 or rows > 10: rows_ok = false
	_check(rows_ok, "wading rows always 1..10")
	var mono := true
	var prev := 0
	var dd := 0.03
	while dd <= 0.36 + 1.0e-6:
		var ddc: float = minf(dd, 0.36)
		var r: int = WP.wade_submerge_px(WP.posture_from_depth(ddc), ddc)
		if r < prev: mono = false
		prev = r
		dd += 0.01
	_check(mono, "submerge rows never shrink as depth grows")
	_check(WP.wade_submerge_px(WP.SWIM, 0.6) == 0, "wade_submerge_px(Swim) is 0")
	_check(WP.submerge_px(WP.DRY, 0.0) == 0, "submerge_px(Dry) is 0")
	_check(WP.submerge_px(WP.WAIST, 0.36) == 10, "submerge_px(Waist 0.36) is 10")
	_check(WP.submerge_px(WP.SWIM, 0.361) == WP.FLOAT_SUBMERGE_PX, "submerge_px(Swim) is 11 (FLOAT_SUBMERGE_PX)")
	_check(WP.submerge_px(WP.SWIM, 1.0) == 11, "submerge_px(Swim 1.0) is 11")

	# current_push_scales_with_depth_and_swimming_and_keeps_direction
	var flow := Vector2(0.6, 0.8)
	_check(WP.current_push(WP.DRY, 0.0, flow, 0.8, 0.016) == Vector2.ZERO, "dry land is never pushed")
	_check(WP.current_push(WP.SWIM, 0.6, flow, 0.0, 0.016) == Vector2.ZERO, "still water never pushes")
	_check(WP.current_push(WP.SWIM, 0.6, Vector2.ZERO, 0.8, 0.016) == Vector2.ZERO, "zero flow vector never pushes")
	var ankle: Vector2 = WP.current_push(WP.ANKLE, 0.10, flow, 0.8, 0.016)
	var waist: Vector2 = WP.current_push(WP.WAIST, 0.35, flow, 0.8, 0.016)
	var swim: Vector2 = WP.current_push(WP.SWIM, 0.60, flow, 0.8, 0.016)
	_check(ankle.length() > 0.0, "ankle current push > 0")
	_check(waist.length() > ankle.length(), "waist is pulled harder than ankles")
	_check(swim.length() > waist.length(), "swimming is carried hardest")
	_check(_approx(ankle.x / ankle.length(), 0.6, 1e-3) and _approx(ankle.y / ankle.length(), 0.8, 1e-3), "push keeps the flow direction")
	var doubled: Vector2 = WP.current_push(WP.SWIM, 0.60, flow, 0.8, 0.032)
	_check(_approx(doubled.length(), swim.length() * 2.0, 1e-4), "double dt = double displacement")
	var scaled: Vector2 = WP.current_push(WP.SWIM, 0.60, Vector2(3.0, 4.0), 0.8, 0.016)
	_check(_approx(scaled.x, swim.x, 1e-4) and _approx(scaled.y, swim.y, 1e-4), "non-unit flow vectors are normalized")
	_check(WP.RIVER_FLOW_MAX_PX_PER_SEC * 0.56 < WP.SWIM_SPEED_MULT * 68.0, "full current never outruns a swimmer")

	# depth_tint_steps_through_the_water_palette
	_check(WP.depth_water_tint(0.05) == WP.COLOR_SHOAL, "tint 0.05 = shoal")
	_check(WP.depth_water_tint(0.30) == WP.COLOR_SHALLOW, "tint 0.30 = shallow")
	_check(WP.depth_water_tint(0.36) == WP.COLOR_MID, "tint 0.36 = mid")
	_check(WP.depth_water_tint(0.60) == WP.COLOR_DEEP, "tint 0.60 = deep")
	_check(WP.depth_water_tint(0.80) == WP.COLOR_ABYSS, "tint 0.80 = abyss")
	var lum := func(c: Color) -> int: return c.r8 + c.g8 + c.b8
	_check(lum.call(WP.COLOR_SHOAL) > lum.call(WP.COLOR_SHALLOW) and lum.call(WP.COLOR_SHALLOW) > lum.call(WP.COLOR_MID)
		and lum.call(WP.COLOR_MID) > lum.call(WP.COLOR_DEEP) and lum.call(WP.COLOR_DEEP) > lum.call(WP.COLOR_ABYSS),
		"tint darkens band by band")

	# shadow levels (runtime.rs:2858-2864)
	_check(WP.shadow_level(0.0) == 0 and WP.shadow_level(2.5) == 0, "shadow level 0 up to 2.5 px lift")
	_check(WP.shadow_level(2.51) == 1 and WP.shadow_level(7.5) == 1, "shadow level 1 for 2.5..7.5 px lift")
	_check(WP.shadow_level(7.51) == 2 and WP.shadow_level(12.0) == 2, "shadow level 2 above 7.5 px lift")

	# Dir8 (player_art.rs)
	_check(WP.dir8_from_vec(1.0, 0.0) == WP.DIR_RIGHT, "Dir8 (1,0) = Right")
	_check(WP.dir8_from_vec(1.0, 1.0) == WP.DIR_DOWN_RIGHT, "Dir8 (1,1) = DownRight")
	_check(WP.dir8_from_vec(0.0, 1.0) == WP.DIR_DOWN, "Dir8 (0,1) = Down")
	_check(WP.dir8_from_vec(-1.0, 1.0) == WP.DIR_DOWN_LEFT, "Dir8 (-1,1) = DownLeft")
	_check(WP.dir8_from_vec(-1.0, 0.0) == WP.DIR_LEFT, "Dir8 (-1,0) = Left")
	_check(WP.dir8_from_vec(-1.0, -1.0) == WP.DIR_UP_LEFT, "Dir8 (-1,-1) = UpLeft")
	_check(WP.dir8_from_vec(0.0, -1.0) == WP.DIR_UP, "Dir8 (0,-1) = Up")
	_check(WP.dir8_from_vec(1.0, -1.0) == WP.DIR_UP_RIGHT, "Dir8 (1,-1) = UpRight")
	_check(WP.dir8_from_vec(0.0, 0.0) == -1 and WP.dir8_from_vec(0.0001, 0.0001) == -1, "Dir8 zero/tiny = -1")
	_check(WP.dir8_is_back(WP.DIR_UP) and WP.dir8_is_back(WP.DIR_UP_LEFT) and WP.dir8_is_back(WP.DIR_UP_RIGHT), "Up/UpLeft/UpRight are back views")
	_check(not WP.dir8_is_back(WP.DIR_DOWN) and not WP.dir8_is_back(WP.DIR_RIGHT), "Down/Right show the face")

	# fall parameters (runtime.rs:1999-2004)
	var fp0: Dictionary = WP.fall_params(0.0)
	_check(fmt_ok(fp0, 0.22, 4.0), "fall 0 px: duration 0.22, arc 4.0 (got %s)" % [str(fp0)])
	var fp21: Dictionary = WP.fall_params(21.0)
	_check(fmt_ok(fp21, 0.255, 6.94), "fall 21 px (1 tier): duration 0.255, arc 6.94 (got %s)" % [str(fp21)])
	var fp168: Dictionary = WP.fall_params(168.0)
	_check(fmt_ok(fp168, 0.52, 20.0), "fall 168 px (8 tiers): duration clamps 0.52, arc clamps 20 (got %s)" % [str(fp168)])
	_check(fmt_ok(WP.fall_params(-5.0), 0.22, 4.0), "negative drop clamps to 0")

	# massive drop apron: deep-water tint at 0.36 = MID (matches runtime test)
	_check(WP.depth_water_tint(0.36) == WP.COLOR_MID, "0.36 depth tint is MID (runtime wade test parity)")


func fmt_ok(p: Dictionary, dur: float, arc: float) -> bool:
	return _approx(float(p["duration"]), dur, 1e-4) and _approx(float(p["arc_h"]), arc, 1e-4)


func _run_moving(state, dir: Vector2, speed: float, seconds: float) -> float:
	var steps: int = int(round(seconds / DT))
	var moved: float = 0.0
	for _i in range(steps):
		var step: Vector2 = state.integrate(DT, dir, speed, Vector2.ZERO, true)
		state.confirm_walk(DT, step)
		moved += step.length()
	return moved


# ======================================================================================
# [2] Locomotion — port of src/smooth_terrain/locomotion.rs tests
# ======================================================================================
func _speed_after(dt: float, seconds: float, input: bool) -> float:
	var state = WP.Locomotion.new()
	var steps: int = int(round(seconds / dt))
	for _i in range(steps):
		var dir := Vector2(1.0, 0.0) if input else Vector2.ZERO
		var step: Vector2 = state.integrate(dt, dir, 68.0, Vector2.ZERO, true)
		state.confirm_walk(dt, step)
	return state.speed()


func _test_locomotion() -> void:
	print("[2] locomotion pure math (locomotion.rs tests)")

	# acceleration_and_braking_are_smooth_and_frame_rate_independent
	var first: float = _speed_after(DT, DT, true)
	_check(first > 0.0 and first < 68.0 * 0.35, "first frame far below top speed (%.3f)" % first)
	var at_200ms: float = _speed_after(DT, 0.20, true)
	_check(at_200ms > 60.0 and at_200ms < 68.0, "200 ms in: still accelerating, most of the way (%.3f)" % at_200ms)
	var slow: float = _speed_after(1.0 / 60.0, 0.20, true)
	var fast: float = _speed_after(1.0 / 144.0, 0.20, true)
	_check(absf(slow - fast) < 0.15, "frame-rate independence: 60 Hz %.4f vs 144 Hz %.4f" % [slow, fast])
	var state = WP.Locomotion.new()
	_run_moving(state, Vector2(1.0, 0.0), 68.0, 0.5)
	_check(absf(state.speed() - 68.0) < 0.05, "after 0.5 s: at walk speed 68")
	for _i in range(30):
		var st: Vector2 = state.integrate(DT, Vector2.ZERO, 68.0, Vector2.ZERO, true)
		state.confirm_walk(DT, st)
	_check(state.velocity == Vector2.ZERO, "braking settles at rest")
	var state2 = WP.Locomotion.new()
	_run_moving(state2, Vector2(1.0, 0.0), 104.0, 0.6)
	var dist: float = 0.0
	for _i in range(30):
		var st2: Vector2 = state2.integrate(DT, Vector2.ZERO, 104.0, Vector2.ZERO, true)
		state2.confirm_walk(DT, st2)
		dist += st2.length()
	_check(dist < 8.0, "sprint brake glide is short (~4 px), got %.2f" % dist)

	# reversal_eases_through_zero_and_stays_bounded
	var s3 = WP.Locomotion.new()
	_run_moving(s3, Vector2(1.0, 0.0), 104.0, 0.6)
	_check(s3.velocity.x > 100.0, "reversal setup: sprinting right")
	var st3: Vector2 = s3.integrate(DT, Vector2(-1.0, 0.0), 104.0, Vector2.ZERO, true)
	s3.confirm_walk(DT, st3)
	_check(s3.velocity.x > 0.0, "one frame must not flip velocity (x=%.3f)" % s3.velocity.x)
	var crossed: bool = false
	var bounded: bool = true
	for _i in range(30):
		var step3: Vector2 = s3.integrate(DT, Vector2(-1.0, 0.0), 104.0, Vector2.ZERO, true)
		s3.confirm_walk(DT, step3)
		if s3.velocity.x < -104.1: bounded = false
		if s3.velocity.x < 0.0: crossed = true
	_check(crossed, "velocity reverses within half a second")
	_check(bounded, "reverse velocity never exceeds the target speed")
	_check(absf(s3.velocity.x + 104.0) < 0.1, "settles at reverse speed (x=%.3f)" % s3.velocity.x)

	# slope_factor_slows_uphill_boosts_downhill_and_smooths
	var uphill := Vector2(0.8, 0.0)
	_check(absf(WP.slope_factor_target(uphill, Vector2(1.0, 0.0)) - (1.0 - 0.26 * 0.8)) < 1e-5, "slope target uphill 0.8 = 1 - 0.26*0.8")
	_check(absf(WP.slope_factor_target(uphill, Vector2(-1.0, 0.0)) - (1.0 + 0.08 * 0.8)) < 1e-5, "slope target downhill 0.8 = 1 + 0.08*0.8")
	_check(WP.slope_factor_target(Vector2.ZERO, Vector2(1.0, 0.0)) == 1.0, "flat gradient is neutral")
	_check(WP.slope_factor_target(Vector2(1.0, 0.0), Vector2.ZERO) == 1.0, "zero direction is neutral")
	_check(WP.slope_factor_target(Vector2(10.0, 0.0), Vector2(1.0, 0.0)) == WP.Locomotion.SLOPE_SPEED_MIN, "slope target clamps at SLOPE_SPEED_MIN")
	_check(WP.slope_factor_target(Vector2(10.0, 0.0), Vector2(-1.0, 0.0)) == WP.Locomotion.SLOPE_SPEED_MAX, "slope target clamps at SLOPE_SPEED_MAX")
	var flat = WP.Locomotion.new()
	var hill = WP.Locomotion.new()
	_run_moving(flat, Vector2(1.0, 0.0), 68.0, 1.0)
	for _i in range(60):
		var st4: Vector2 = hill.integrate(DT, Vector2(1.0, 0.0), 68.0, uphill, true)
		hill.confirm_walk(DT, st4)
	_check(hill.speed() < flat.speed() - 12.0, "uphill slows steady speed (flat %.2f, uphill %.2f)" % [flat.speed(), hill.speed()])
	var fresh = WP.Locomotion.new()
	var raw: float = WP.slope_factor_target(uphill, Vector2(1.0, 0.0))
	for _i in range(12):
		var st5: Vector2 = fresh.integrate(DT, Vector2(1.0, 0.0), 68.0, uphill, true)
		fresh.confirm_walk(DT, st5)
	_check(fresh.slope_factor < 1.0 and fresh.slope_factor > raw, "slope factor is low-passed (between raw %.3f and 1.0: %.3f)" % [raw, fresh.slope_factor])
	var air = WP.Locomotion.new()
	for _i in range(30):
		var st6: Vector2 = air.integrate(DT, Vector2(1.0, 0.0), 68.0, uphill, false)
		air.confirm_walk(DT, st6)
	_check(absf(air.slope_factor - 1.0) < 1e-3, "airborne hops ignore the slope factor")

	# walk_run_gait_uses_hysteresis
	var gait = WP.Locomotion.new()
	_check(not gait.update_gait(85.9, true), "85.9 px/s stays Walk")
	_check(gait.update_gait(86.0, true), "enters Run at 86 px/s")
	_check(gait.update_gait(82.0, true), "hysteresis holds Run above exit")
	_check(gait.update_gait(82.0, false), "releasing Shift holds Run until slow")
	_check(not gait.update_gait(79.9, false), "below 80 falls back to Walk")
	_check(not gait.update_gait(90.0, false), "Run never enters without sprint intent")
	_check(gait.update_gait(90.0, true), "enters Run again with sprint intent at 90")
	var fastest_walk: float = 68.0 * WP.Locomotion.SLOPE_SPEED_MAX
	_check(fastest_walk < 80.0, "fastest downhill walk (%.2f) is below RUN_EXIT_SPEED" % fastest_walk)
	_check(gait.update_gait(fastest_walk, false) == false, "fastest downhill walk never latches Run")
	gait.stop()
	_check(not gait.running and gait.velocity == Vector2.ZERO, "stop() clears gait and velocity")

	# airborne_hop_preserves_momentum_and_steers_gently
	var hop = WP.Locomotion.new()
	_run_moving(hop, Vector2(1.0, 0.0), 104.0, 0.5)
	_check(absf(hop.speed() - 104.0) < 0.1, "air setup: sprinting at 104")
	var entry_x: float = hop.velocity.x
	for _i in range(18):
		var st7: Vector2 = hop.integrate(DT, Vector2.ZERO, 104.0, Vector2(0.4, 0.0), false)
		hop.confirm_walk(DT, st7)
	_check(hop.speed() > entry_x * 0.80, "airborne hop carries momentum (104 -> %.2f)" % hop.speed())
	_check(hop.velocity.x > 0.0 and absf(hop.velocity.y) < 0.01, "no-input air drag keeps the heading")
	var before: float = hop.speed()
	for _i in range(12):
		var st8: Vector2 = hop.integrate(DT, Vector2(0.0, 1.0), 104.0, Vector2(0.4, 0.0), false)
		hop.confirm_walk(DT, st8)
	_check(hop.velocity.y > 30.0, "air input steers toward down (y=%.2f)" % hop.velocity.y)
	_check(absf(hop.speed() - before) < 1.0, "air steering preserves momentum magnitude (%.2f -> %.2f)" % [before, hop.speed()])
	var hop2 = WP.Locomotion.new()
	for _i in range(30):
		var st9: Vector2 = hop2.integrate(DT, Vector2(1.0, 0.0), 68.0, Vector2.ZERO, false)
		hop2.confirm_walk(DT, st9)
	_check(hop2.speed() > 30.0 and hop2.speed() < 68.0, "from-rest hop drift eases below walk speed (%.2f)" % hop2.speed())
	var slow_launch = WP.Locomotion.new()
	slow_launch.velocity = Vector2(52.0, 0.0)
	for _i in range(20):
		var st10: Vector2 = slow_launch.integrate(DT, Vector2(1.0, 0.0), 68.0, Vector2(1.0, 0.0), false)
		slow_launch.confirm_walk(DT, st10)
	_check(absf(slow_launch.speed() - 52.0) < 0.5, "airborne steering keeps a slow launch speed (%.2f)" % slow_launch.speed())

	# stride_distance_weights_climbs_fully_and_descents_lightly
	var flat_d: float = WP.stride_distance(Vector2(1.0, 0.0), 0.0)
	var up_d: float = WP.stride_distance(Vector2(1.0, 0.0), 1.0)
	var down_d: float = WP.stride_distance(Vector2(1.0, 0.0), -1.0)
	_check(absf(flat_d - 1.0) < 1e-5, "flat stride distance = ground distance")
	_check(absf(up_d - sqrt(2.0)) < 1e-4, "uphill uses the full surface distance")
	_check(absf(down_d - (1.0 + 0.35 * (sqrt(2.0) - 1.0))) < 1e-4, "downhill uses the lighter 0.35 weight")
	_check(up_d > down_d and down_d > flat_d, "climb cadence > descent > flat")
	_check(WP.stride_distance(Vector2.ZERO, 3.0) == 0.0, "no ground movement means no stride")
	_check(is_finite(WP.stride_distance(Vector2(1.0, 0.0), 1.0e9)), "absurd drop clamps and stays finite")
	_check(WP.stride_distance(Vector2(1.0, 0.0), NAN) == 1.0, "NaN dz falls back to ground distance")

	# steering_fan_orders_direct_rotations_and_axis_fallbacks
	var direct := Vector2(10.0, 0.0)
	var fan: Array = WP.steer_candidates(direct)
	_check(fan.size() == 5, "cardinal input: direct + four rotations")
	_check(fan[0]["direct"] and fan[0]["step"] == direct and fan[0]["penalty"] == 0.0, "fan[0] is the direct step")
	var any_direct := false
	for i in range(1, fan.size()):
		if fan[i]["direct"]: any_direct = true
	_check(not any_direct, "only the first candidate is direct")
	_check(fan[1]["step"].y > 0.0, "+16° rotates clockwise in y-down screen space")
	_check(fan[2]["step"].y < 0.0, "-16° rotates counter-clockwise")
	_check(absf(fan[1]["step"].length() - direct.length()) < 1e-4, "rotations preserve step length")
	_check(fan[1]["penalty"] < fan[3]["penalty"], "wider angles cost more")
	_check(absf(fan[1]["step"].x - 10.0 * cos(0.28)) < 1e-4, "+16° step x = 10*cos(0.28)")
	var diag := Vector2(6.0, 4.0)
	var fan2: Array = WP.steer_candidates(diag)
	_check(fan2.size() == 7, "diagonal input adds x-only and y-only fallbacks")
	_check(fan2[5]["step"].y == 0.0 and absf(fan2[5]["step"].x - 6.0) < 1e-6, "x-only fallback")
	_check(fan2[6]["step"].x == 0.0 and absf(fan2[6]["step"].y - 4.0) < 1e-6, "y-only fallback")
	_check(WP.steer_candidates(Vector2.ZERO).is_empty(), "zero delta has no candidates")
	_check(WP.steer_candidates(Vector2(NAN, 1.0)).is_empty(), "NaN delta has no candidates")


# ======================================================================================
# [3] Animator — port of ALL src/smooth_terrain/anim.rs #[cfg(test)] tests
# ======================================================================================
func _moving_input(dir: Vector2, facing_dir: int, sprinting: bool, speed: float) -> Dictionary:
	var moved: float = speed * DT
	return {
		"facing": facing_dir, "moving": true, "sprinting": sprinting, "dir": dir,
		"moved": moved, "intended": moved, "jump_started": false, "jump_vel": 0.0,
		"cliff_falling": false, "landed": null, "swimming": false,
	}


func _push_seen_clip(a, seen: Array) -> void:
	var c: int = a.clip
	if seen.is_empty() or seen[seen.size() - 1] != c:
		seen.append(c)


func _test_animator() -> void:
	print("[3] Animator (anim.rs state machine + all 18 Rust unit tests, 13 clips)")

	# clip table
	_check(WP.Animator.CLIP_NAMES == WP.CLIP_NAMES, "Animator clip names match WorldPlayer.CLIP_NAMES")
	_check(WP.Animator.CLIP_FRAMES == WP.ANIM_FRAMES, "Animator clip frame counts match ANIM_FRAMES")
	_check(WP.CLIP_NAMES == PlayerArt.ANIM_NAMES, "clip order matches PlayerAnim::ALL / player_art.ANIM_NAMES")
	_check(WP.ANIM_FRAMES == [4, 1, 2, 6, 6, 2, 2, 1, 1, 2, 2, 4, 6], "frame counts Idle4 IdleBlink1 IdleLook2 Walk6 Run6 Turn2 JumpTakeoff2 JumpRise1 JumpApex1 JumpFall2 Land2 SwimIdle4 Swim6")
	_check(WP.CLIP_NAMES.size() == 13, "13 clips")

	# ---- idle_plays_breath_blink_and_glance
	var a = WP.Animator.new()
	var idle_frames := [false, false, false, false]
	var saw_blink: bool = false
	var saw_look := [false, false]
	var idle_input: Dictionary = WP.Animator.idle_input(WP.DIR_DOWN)
	var bad_events: int = 0
	var bad_clips: int = 0
	for _i in range(14 * 60):
		var ev: Dictionary = a.update(DT, idle_input)
		if ev["footstep"] != null or ev["skid"] or ev["bump"] or ev["takeoff"] or ev["apex"] or ev["landed"] != null:
			bad_events += 1
		var cur: Vector2i = a.current()
		match cur.x:
			WP.Animator.IDLE: idle_frames[cur.y] = true
			WP.Animator.IDLE_BLINK: saw_blink = true
			WP.Animator.IDLE_LOOK: saw_look[cur.y] = true
			_: bad_clips += 1
	_check(bad_events == 0, "idle: no footstep/skid/bump/takeoff/apex/landed events")
	_check(bad_clips == 0, "idle: no unexpected clip")
	_check(idle_frames[0] and idle_frames[1] and idle_frames[2] and idle_frames[3], "idle: all 4 breathing frames play")
	_check(saw_blink, "idle: blinks eventually (IdleBlink)")
	_check(saw_look[0] and saw_look[1], "idle: both glance frames play (IdleLook)")

	# ---- idle_glance_is_skipped_when_back_is_turned
	var back_ok: bool = true
	var back_detail: String = ""
	for facing_dir in [WP.DIR_UP, WP.DIR_UP_LEFT, WP.DIR_UP_RIGHT]:
		var b = WP.Animator.new()
		var inp: Dictionary = WP.Animator.idle_input(facing_dir)
		for _i in range(14 * 60):
			b.update(DT, inp)
			if b.clip == WP.Animator.IDLE_LOOK or b.clip == WP.Animator.IDLE_BLINK:
				back_ok = false
				back_detail = "%s clip %d" % [WP.dir8_name(facing_dir), b.clip]
	_check(back_ok, "Up/UpLeft/UpRight skip blink and glance %s" % back_detail)
	var dr = WP.Animator.new()
	var dr_blink: bool = false
	var dr_look: bool = false
	var dr_in: Dictionary = WP.Animator.idle_input(WP.DIR_DOWN_RIGHT)
	for _i in range(14 * 60):
		dr.update(DT, dr_in)
		if dr.clip == WP.Animator.IDLE_BLINK: dr_blink = true
		if dr.clip == WP.Animator.IDLE_LOOK: dr_look = true
	_check(dr_blink, "DownRight shows eyes and blinks")
	_check(dr_look, "DownRight shows eyes and glances")

	# ---- diagonal_movement_plays_the_diagonal_facing
	var diag_ok: bool = true
	for pair in [[Vector2(1, 1), WP.DIR_DOWN_RIGHT], [Vector2(-1, 1), WP.DIR_DOWN_LEFT], [Vector2(-1, -1), WP.DIR_UP_LEFT], [Vector2(1, -1), WP.DIR_UP_RIGHT]]:
		var c = WP.Animator.new()
		var ev: Dictionary = c.update(DT, _moving_input(pair[0], pair[1], false, 68.0))
		if c.clip != WP.Animator.WALK: diag_ok = false
		if ev["footstep"] != null: diag_ok = false
		c.update(DT, WP.Animator.idle_input(pair[1]))
		if c.clip != WP.Animator.IDLE: diag_ok = false
	_check(diag_ok, "diagonal movement plays Walk (first frame below the footfall stride) and Idle retains facing")

	# ---- walk_is_distance_synced_and_emits_alternating_footsteps
	var w = WP.Animator.new()
	var w_input: Dictionary = _moving_input(Vector2(1, 0), WP.DIR_RIGHT, false, 68.0)
	var w_frames := [false, false, false, false, false, false]
	var w_steps: Array = []
	var w_dist: float = 0.0
	var w_clip_ok: bool = true
	for _i in range(2 * 60):
		var ev: Dictionary = w.update(DT, w_input)
		w_dist += float(w_input["moved"])
		var cur: Vector2i = w.current()
		if cur.x != WP.Animator.WALK: w_clip_ok = false
		w_frames[cur.y] = true
		if ev["footstep"] != null:
			if bool(ev["footstep"]["run"]): w_clip_ok = false
			w_steps.append(ev["footstep"])
	_check(w_clip_ok, "2 s of walking: always Walk clip, every footstep run=false")
	_check(w_frames[0] and w_frames[1] and w_frames[2] and w_frames[3] and w_frames[4] and w_frames[5], "Walk: all 6 frames appear")
	var w_expected: int = int(floor(w_dist / 16.0))
	_check(absf(float(w_steps.size()) - float(w_expected)) <= 1.0, "one footfall per 16 px: %d steps over %.1f px (expected ~%d)" % [w_steps.size(), w_dist, w_expected])
	var w_alt: bool = true
	for i in range(1, w_steps.size()):
		if int(w_steps[i - 1]["side"]) == int(w_steps[i]["side"]): w_alt = false
	_check(w_alt and w_steps.size() > 2, "footfalls alternate sides")

	# ---- run_uses_run_clip_and_faster_footfalls_than_walk
	var wa = WP.Animator.new()
	var ra = WP.Animator.new()
	var wi: Dictionary = _moving_input(Vector2(0, 1), WP.DIR_DOWN, false, 68.0)
	var ri: Dictionary = _moving_input(Vector2(0, 1), WP.DIR_DOWN, true, 104.0)
	var walk_steps_n: int = 0
	var run_steps_n: int = 0
	var run_frames := [false, false, false, false, false, false]
	var run_clip_ok: bool = true
	for _i in range(2 * 60):
		if wa.update(DT, wi)["footstep"] != null: walk_steps_n += 1
		var ev: Dictionary = ra.update(DT, ri)
		if ev["footstep"] != null:
			if not bool(ev["footstep"]["run"]): run_clip_ok = false
			run_steps_n += 1
		var cur: Vector2i = ra.current()
		if cur.x != WP.Animator.RUN: run_clip_ok = false
		run_frames[cur.y] = true
	_check(run_clip_ok, "Run clip and run=true footsteps while sprinting")
	_check(run_frames[0] and run_frames[1] and run_frames[2] and run_frames[3] and run_frames[4] and run_frames[5], "Run: all 6 frames appear")
	_check(run_steps_n > walk_steps_n, "run fires more footfalls in the same time (%d vs %d)" % [run_steps_n, walk_steps_n])

	# ---- jump_plays_split_phases_then_lands_and_returns_to_idle
	var ja = WP.Animator.new()
	var z: float = 0.0
	var vel: float = 78.0
	var started: bool = true
	var j_seen: Array = []
	var apex_events: int = 0
	var takeoff_events: int = 0
	var land_events: int = 0
	var landed_reported: bool = false
	for _i in range(240):
		var j_in := {
			"facing": WP.DIR_DOWN, "moving": false, "sprinting": false, "dir": Vector2.ZERO,
			"moved": 0.0, "intended": 0.0, "jump_started": started, "jump_vel": vel,
			"cliff_falling": false, "landed": null, "swimming": false,
		}
		var ev: Dictionary = ja.update(DT, j_in)
		if ev["takeoff"]: takeoff_events += 1
		if ev["apex"]: apex_events += 1
		_push_seen_clip(ja, j_seen)
		if started:
			started = false
		elif z > 0.0 or vel > 0.0:
			z += vel * DT
			vel -= 250.0 * DT
			if z <= 0.0:
				z = 0.0
				var impact: float = clampf(absf(vel) / 78.0, 0.15, 1.0)
				vel = 0.0
				var l_in: Dictionary = WP.Animator.idle_input(WP.DIR_DOWN)
				l_in["landed"] = {"impact": impact, "heavy": false}
				var ev2: Dictionary = ja.update(DT, l_in)
				if ev2["landed"] != null: land_events += 1
				landed_reported = true
				_push_seen_clip(ja, j_seen)
		if landed_reported and not ja.is_airborne() and not ja.is_landing():
			if ja.clip == WP.Animator.IDLE: break
	_check(takeoff_events == 1, "takeoff fires exactly once")
	_check(apex_events == 1, "apex fires exactly once per hop")
	_check(land_events == 1, "landed fires exactly once")
	var order_ok: bool = true
	for must in [WP.Animator.JUMP_TAKEOFF, WP.Animator.JUMP_RISE, WP.Animator.JUMP_APEX, WP.Animator.JUMP_FALL, WP.Animator.LAND, WP.Animator.IDLE]:
		if not j_seen.has(must): order_ok = false
	if order_ok:
		for pr in [[WP.Animator.JUMP_TAKEOFF, WP.Animator.JUMP_RISE], [WP.Animator.JUMP_RISE, WP.Animator.JUMP_APEX], [WP.Animator.JUMP_APEX, WP.Animator.JUMP_FALL], [WP.Animator.JUMP_FALL, WP.Animator.LAND], [WP.Animator.LAND, WP.Animator.IDLE]]:
			if not (j_seen.find(pr[0]) < j_seen.find(pr[1])): order_ok = false
	_check(order_ok, "hop clip order JumpTakeoff → JumpRise → JumpApex → JumpFall → Land → Idle (%s)" % [str(j_seen)])

	# ---- landing_takes_priority_and_jump_can_cancel_land_recovery
	var la = WP.Animator.new()
	var land_in: Dictionary = WP.Animator.idle_input(WP.DIR_DOWN)
	land_in["landed"] = {"impact": 0.8, "heavy": true}
	var lev: Dictionary = la.update(DT, land_in)
	_check(lev["landed"] != null and _approx(float(lev["landed"]["impact"]), 0.8) and bool(lev["landed"]["heavy"]), "landed event echoes impact 0.8 heavy")
	_check(la.clip == WP.Animator.LAND and la.is_landing(), "landing owns the body (Land clip, is_landing)")
	var jump_in: Dictionary = WP.Animator.idle_input(WP.DIR_DOWN)
	jump_in["jump_started"] = true
	jump_in["jump_vel"] = 78.0
	var jev: Dictionary = la.update(DT, jump_in)
	_check(jev["takeoff"] and la.clip == WP.Animator.JUMP_TAKEOFF and la.is_airborne(), "jump during land recovery cancels into Takeoff")

	# ---- cliff_fall_flutters_then_heavy_land_recovers
	var ca = WP.Animator.new()
	var fall_in: Dictionary = WP.Animator.idle_input(WP.DIR_LEFT)
	fall_in["cliff_falling"] = true
	var fall_frames := [false, false]
	var fall_clip_ok: bool = true
	for _i in range(20):
		ca.update(DT, fall_in)
		var cur: Vector2i = ca.current()
		if cur.x != WP.Animator.JUMP_FALL: fall_clip_ok = false
		fall_frames[cur.y] = true
	_check(fall_clip_ok, "cliff fall flutters with JumpFall")
	_check(fall_frames[0] and fall_frames[1], "both fall flutter frames play")
	var heavy_in: Dictionary = WP.Animator.idle_input(WP.DIR_LEFT)
	heavy_in["landed"] = {"impact": 0.95, "heavy": true}
	ca.update(DT, heavy_in)
	_check(ca.clip == WP.Animator.LAND, "cliff touchdown plays Land")
	var rec_clips: Array = []
	var land_frames := [false, false]
	var idle_in: Dictionary = WP.Animator.idle_input(WP.DIR_LEFT)
	for _i in range(40):
		ca.update(DT, idle_in)
		if ca.clip == WP.Animator.LAND: land_frames[ca.frame] = true
		if rec_clips.is_empty() or rec_clips[rec_clips.size() - 1] != ca.clip: rec_clips.append(ca.clip)
	_check(rec_clips[0] == WP.Animator.LAND and rec_clips[rec_clips.size() - 1] == WP.Animator.IDLE, "heavy recovery: Land → Idle")
	_check(land_frames[0] and land_frames[1], "both Land frames play during the heavy recovery")

	# ---- cliff_flight_wins_over_a_same_frame_landing_flag
	var fa = WP.Animator.new()
	var both_in: Dictionary = WP.Animator.idle_input(WP.DIR_DOWN)
	both_in["cliff_falling"] = true
	both_in["landed"] = {"impact": 0.4, "heavy": false}
	var bev: Dictionary = fa.update(DT, both_in)
	_check(bev["landed"] == null, "a landing flag on the drop frame emits no phantom landing")
	_check(fa.clip == WP.Animator.JUMP_FALL and not fa.is_landing(), "cliff flight owns the body")
	var touch_in: Dictionary = WP.Animator.idle_input(WP.DIR_DOWN)
	touch_in["landed"] = {"impact": 0.9, "heavy": true}
	var tev: Dictionary = fa.update(DT, touch_in)
	_check(tev["landed"] != null and _approx(float(tev["landed"]["impact"]), 0.9) and fa.clip == WP.Animator.LAND, "touchdown lands normally once cliff_falling clears")

	# ---- sharp_reversal_skids_once_and_then_resumes_walk
	var sa = WP.Animator.new()
	var right_in: Dictionary = _moving_input(Vector2(1, 0), WP.DIR_RIGHT, false, 68.0)
	for _i in range(30): sa.update(DT, right_in)
	var left_in: Dictionary = _moving_input(Vector2(-1, 0), WP.DIR_LEFT, false, 68.0)
	var sev: Dictionary = sa.update(DT, left_in)
	_check(sev["skid"], "reversal triggers the skid one-shot")
	_check(sa.clip == WP.Animator.TURN, "reversal plays Turn")
	var second_skids: int = 0
	var saw_walk: bool = false
	for _i in range(40):
		var ev: Dictionary = sa.update(DT, left_in)
		if ev["skid"]: second_skids += 1
		if sa.clip == WP.Animator.WALK: saw_walk = true
	_check(second_skids == 0, "no repeated skid on continuous left movement")
	_check(saw_walk, "Walk resumes after the Turn one-shot")

	# ---- tiny_direction_noise_does_not_skid
	var ta = WP.Animator.new()
	for _i in range(20): ta.update(DT, right_in)
	var down_in: Dictionary = _moving_input(Vector2(0, 1), WP.DIR_DOWN, false, 68.0)
	var tev2: Dictionary = ta.update(DT, down_in)
	_check(not tev2["skid"], "90-degree turn does not skid")
	_check(ta.clip == WP.Animator.WALK, "90-degree turn keeps walking")

	# ---- skid_reads_a_quick_tap_reverse_but_not_a_late_one
	var quick = WP.Animator.new()
	var quick_idle: Dictionary = WP.Animator.idle_input(WP.DIR_RIGHT)
	for _i in range(20): quick.update(DT, right_in)
	for _i in range(3): quick.update(DT, quick_idle)
	var qev: Dictionary = quick.update(DT, left_in)
	_check(qev["skid"] and quick.clip == WP.Animator.TURN, "tap-reverse within 0.16 s memory window skids")
	var slow = WP.Animator.new()
	for _i in range(20): slow.update(DT, right_in)
	for _i in range(20): slow.update(DT, quick_idle)
	var sev2: Dictionary = slow.update(DT, left_in)
	_check(not sev2["skid"] and slow.clip == WP.Animator.WALK, "reversal after standing 0.3 s does not skid (Walk)")

	# ---- pushing_into_a_wall_bumps_periodically_without_footsteps
	var pa = WP.Animator.new()
	var push_in := {
		"facing": WP.DIR_RIGHT, "moving": false, "sprinting": false, "dir": Vector2(1, 0),
		"moved": 0.0, "intended": 68.0 * DT, "jump_started": false, "jump_vel": 0.0,
		"cliff_falling": false, "landed": null, "swimming": false,
	}
	var bumps: int = 0
	var push_ok: bool = true
	for _i in range(60 * 2):
		var ev: Dictionary = pa.update(DT, push_in)
		if ev["footstep"] != null: push_ok = false
		if ev["bump"]: bumps += 1
		if pa.clip != WP.Animator.WALK or pa.frame != 0: push_ok = false
	_check(push_ok, "wall push: no footsteps, Walk frame 0 held")
	_check(bumps >= 5 and bumps <= 7, "bump scuff every 0.36 s → 6 in 2 s (got %d)" % bumps)

	# ---- walking_again_after_landing_does_not_skid_from_stale_direction
	var wa2 = WP.Animator.new()
	for _i in range(20): wa2.update(DT, right_in)
	var land2: Dictionary = WP.Animator.idle_input(WP.DIR_RIGHT)
	land2["landed"] = {"impact": 0.4, "heavy": false}
	wa2.update(DT, land2)
	var idle_r: Dictionary = WP.Animator.idle_input(WP.DIR_RIGHT)
	for _i in range(20): wa2.update(DT, idle_r)
	var ev3: Dictionary = wa2.update(DT, left_in)
	_check(not ev3["skid"], "landing/idle clears the previous travel direction (no stale skid)")

	# ---- reset_returns_to_initial_idle_state
	var ra2 = WP.Animator.new()
	var run_up: Dictionary = _moving_input(Vector2(0, -1), WP.DIR_UP, true, 104.0)
	for _i in range(40): ra2.update(DT, run_up)
	ra2.reset()
	_check(ra2.current() == Vector2i(WP.Animator.IDLE, 0), "reset returns to Idle frame 0")
	_check(not ra2.is_airborne() and not ra2.is_landing() and ra2.stride_phase_rad() == 0.0, "reset clears airborne/landing/stride phase")

	# ---- swimming_plays_distance_synced_stroke_cycle_and_idle_tread
	var sw = WP.Animator.new()
	var sw_idle: Dictionary = WP.Animator.swim_idle_input(WP.DIR_DOWN)
	var sw_frames := [false, false, false, false]
	var sw_ok: bool = true
	for _i in range(90):
		var ev: Dictionary = sw.update(DT, sw_idle)
		if sw.clip != WP.Animator.SWIM_IDLE: sw_ok = false
		sw_frames[sw.frame] = true
		if ev["footstep"] != null or ev["landed"] != null or int(ev["swim_stroke"]) >= 0: sw_ok = false
	_check(sw_ok, "treading: always SwimIdle, no events")
	_check(sw_frames[0] and sw_frames[1] and sw_frames[2] and sw_frames[3], "SwimIdle: all 4 frames play")
	_check(sw.is_swimming(), "treading enters the swim state")
	var sw_speed: float = 68.0 * WP.SWIM_SPEED_MULT
	var sw_moving: Dictionary = {
		"facing": WP.DIR_RIGHT, "moving": true, "sprinting": false, "dir": Vector2(1, 0),
		"moved": sw_speed * DT, "intended": sw_speed * DT, "jump_started": false, "jump_vel": 0.0,
		"cliff_falling": false, "landed": null, "swimming": true,
	}
	var swim_frames := [false, false, false, false, false, false]
	var strokes: Array = []
	var sw_dist: float = 0.0
	var sw_move_ok: bool = true
	for _i in range(3 * 60):
		var ev: Dictionary = sw.update(DT, sw_moving)
		sw_dist += float(sw_moving["moved"])
		if sw.clip != WP.Animator.SWIM: sw_move_ok = false
		swim_frames[sw.frame] = true
		if int(ev["swim_stroke"]) >= 0: strokes.append(int(ev["swim_stroke"]))
		if ev["footstep"] != null: sw_move_ok = false
	_check(sw_move_ok, "swimming: always Swim clip, no footstep events")
	_check(swim_frames[0] and swim_frames[1] and swim_frames[2] and swim_frames[3] and swim_frames[4] and swim_frames[5], "Swim: all 6 frames play")
	var sw_expected: int = int(floor(sw_dist / (30.0 * 0.5)))
	_check(absf(float(strokes.size()) - float(sw_expected)) <= 1.0, "2 strokes per 30 px cycle: %d strokes over %.1f px (expected ~%d)" % [strokes.size(), sw_dist, sw_expected])
	var stroke_alt: bool = true
	for i in range(1, strokes.size()):
		if strokes[i - 1] == strokes[i]: stroke_alt = false
	_check(stroke_alt and strokes.size() > 2, "stroke arms alternate")
	# distance sync: 1 px frames visit 0..5 in order, then wrap to 0 on the 30 px cycle
	var b2 = WP.Animator.new()
	var sw_fast: Dictionary = {
		"facing": WP.DIR_LEFT, "moving": true, "sprinting": true, "dir": Vector2(-1, 0),
		"moved": 1.0, "intended": 1.0, "jump_started": false, "jump_vel": 0.0,
		"cliff_falling": false, "landed": null, "swimming": true,
	}
	var order: Array = []
	var fast_clip_ok: bool = true
	for _i in range(int(WP.Animator.SWIM_CYCLE_PX) + 2):
		b2.update(DT, sw_fast)
		if b2.clip != WP.Animator.SWIM: fast_clip_ok = false
		if order.is_empty() or order[order.size() - 1] != b2.frame: order.append(b2.frame)
	_check(fast_clip_ok, "1 px swim frames: always Swim clip")
	_check(order == [0, 1, 2, 3, 4, 5, 0], "swim frames distance-synced 0..5 then wrap (got %s)" % [str(order)])
	var tread_ev: Dictionary = b2.update(DT, WP.Animator.swim_idle_input(WP.DIR_LEFT))
	_check(int(tread_ev["swim_stroke"]) < 0 and b2.current() == Vector2i(WP.Animator.SWIM_IDLE, 0), "a frame without movement while swimming treads immediately (SwimIdle 0)")

	# ---- swimming_beats_landing_and_leaving_water_resumes_ground_clips
	var sb = WP.Animator.new()
	var touch_sw: Dictionary = WP.Animator.swim_idle_input(WP.DIR_UP)
	touch_sw["landed"] = {"impact": 0.45, "heavy": false}
	var tsev: Dictionary = sb.update(DT, touch_sw)
	_check(tsev["landed"] == null, "deep-water touchdown emits no dry landing")
	_check(sb.current() == Vector2i(WP.Animator.SWIM_IDLE, 0) and sb.is_swimming(), "deep-water touchdown shows SwimIdle, is_swimming")
	var hop_sw: Dictionary = WP.Animator.swim_idle_input(WP.DIR_UP)
	hop_sw["jump_started"] = true
	sb.update(DT, hop_sw)
	_check(sb.clip == WP.Animator.SWIM_IDLE or sb.clip == WP.Animator.SWIM, "Space while swimming is ignored (still Swim/SwimIdle)")
	_check(sb.is_swimming(), "still swimming after a Space press")
	var leave_in: Dictionary = _moving_input(Vector2(0, 1), WP.DIR_DOWN, false, 68.0)
	var lvev: Dictionary = sb.update(DT, leave_in)
	_check(not sb.is_swimming(), "leaving deep water exits the swim state on the same frame")
	_check(sb.clip == WP.Animator.WALK and int(lvev["swim_stroke"]) < 0, "leaving water resumes Walk with no swim stroke")
	var lvev2: Dictionary = sb.update(DT, WP.Animator.idle_input(WP.DIR_DOWN))
	_check(sb.clip == WP.Animator.IDLE and lvev2["footstep"] == null, "then Idle, no footstep")
	var re_in: Dictionary = {
		"facing": WP.DIR_RIGHT, "moving": true, "sprinting": false, "dir": Vector2(1, 0),
		"moved": 1.0, "intended": 1.0, "jump_started": false, "jump_vel": 0.0,
		"cliff_falling": false, "landed": null, "swimming": true,
	}
	sb.update(DT, re_in)
	_check(sb.current() == Vector2i(WP.Animator.SWIM, 0) and sb.is_swimming(), "re-entering water starts a fresh stroke session at Swim frame 0")

	# ---- swimming_has_no_turn_skid_or_footsteps
	var nc = WP.Animator.new()
	var nc_right: Dictionary = re_in.duplicate()
	nc_right["dir"] = Vector2(1, 0); nc_right["moved"] = 2.0; nc_right["intended"] = 2.0; nc_right["facing"] = WP.DIR_RIGHT
	for _i in range(10): nc.update(DT, nc_right)
	var nc_left: Dictionary = re_in.duplicate()
	nc_left["dir"] = Vector2(-1, 0); nc_left["moved"] = 2.0; nc_left["intended"] = 2.0; nc_left["facing"] = WP.DIR_LEFT
	var saw_turn: bool = false
	var no_skid: bool = true
	for _i in range(10):
		var ev: Dictionary = nc.update(DT, nc_left)
		if ev["skid"]: no_skid = false
		if ev["footstep"] != null: no_skid = false
		if nc.clip == WP.Animator.TURN: saw_turn = true
	_check(no_skid, "swimming reverses emit no skid/footstep")
	_check(not saw_turn, "swimming reverses smoothly without a Turn one-shot")


# ======================================================================================
# [4] WorldPlayer ground movement (runtime.rs move_explorer glue)
# ======================================================================================
func _test_player_ground() -> void:
	print("[4] WorldPlayer ground movement (accelerate, brake, gait, diagonal, slope, walls, skid)")
	var core := _flat_core()
	var p = _new_player(Vector2(100, 100), core)
	_check(_approx(p.locomotion.speed(), 0.0), "spawn at rest")
	var f: Dictionary = _steps(p, core, {"right": true}, 120)
	_check(absf(p.locomotion.speed() - 68.0) < 0.05, "2 s walk settles at 68 px/s (got %.3f)" % p.locomotion.speed())
	_check(p.pos.x > 231.0 and p.pos.x < 233.6, "walk distance over 2 s ≈ 132 px (x=%.2f)" % p.pos.x)
	_check(absf(p.pos.y - 100.0) < 1e-6, "flat walk keeps y")
	_check(p.facing == WP.DIR_RIGHT, "walking right faces Right (dir index 6)")
	_check(f["clip"] == WP.CLIP_WALK, "walking plays Walk")
	_check(not p.running_gait, "walking without Shift never enters Run")
	_check(p.moving, "moving flag set while walking")

	# brake: release input, settle to rest
	var x_release: float = p.pos.x
	_steps(p, core, {}, 30)
	_check(p.locomotion.speed() == 0.0, "releasing input brakes to a complete stop")
	_check(p.pos.x - x_release > 0.5 and p.pos.x - x_release < 5.0, "brake glide is short (%.2f px)" % (p.pos.x - x_release))
	_check(not p.moving, "not moving after braking")
	_check(p.clip() == WP.CLIP_IDLE or p.clip() == WP.CLIP_IDLE_BLINK or p.clip() == WP.CLIP_IDLE_LOOK, "idle clip after braking")

	# sprint from rest starts in Walk, enters Run (gait hysteresis at player level)
	p.reset(Vector2(100, 100))
	var f1: Dictionary = p.step(DT, {"right": true, "sprint": true}, core)
	_check(f1["clip"] == WP.CLIP_WALK and not p.running_gait, "sprint from rest starts in Walk")
	var saw_run: bool = false
	for _i in range(179):
		var fs: Dictionary = p.step(DT, {"right": true, "sprint": true}, core)
		if fs["clip"] == WP.CLIP_RUN: saw_run = true
	_check(saw_run, "sprint reaches the Run clip")
	_check(p.running_gait, "running gait entered")
	_check(absf(p.locomotion.speed() - 104.0) < 0.05, "sprint settles at 104 px/s (got %.3f)" % p.locomotion.speed())
	# release Shift: Run holds one frame (hysteresis), then eases to Walk
	p.step(DT, {"right": true}, core)
	_check(p.running_gait and p.clip() == WP.CLIP_RUN, "one frame after Shift release still Run (hysteresis)")
	var release_frames: int = 0
	while p.running_gait and release_frames < 30:
		p.step(DT, {"right": true}, core)
		release_frames += 1
	_check(release_frames >= 2 and release_frames <= 12, "Run→Walk handover after %d frames (~0.06-0.2 s)" % release_frames)
	_steps(p, core, {"right": true}, 60)
	_check(absf(p.locomotion.speed() - 68.0) < 0.05, "settled back at walk speed 68")
	_check(p.clip() == WP.CLIP_WALK, "Walk clip restored after the handover")

	# diagonal: normalised speed, 8-way facing
	p.reset(Vector2(100, 100))
	_steps(p, core, {"right": true, "down": true}, 90)
	_check(p.facing == WP.DIR_DOWN_RIGHT, "diagonal input faces DownRight (dir index 7)")
	_check(absf(p.locomotion.velocity.x - p.locomotion.velocity.y) < 0.01, "diagonal velocity components equal")
	_check(absf(p.locomotion.speed() - 68.0) < 0.05, "diagonal speed stays 68 px/s (normalised)")
	_check(p.pos.x > 110.0 and p.pos.y > 110.0, "diagonal moves both axes")

	# skid: sharp reversal plays Turn (player level)
	p.reset(Vector2(100, 100))
	_steps(p, core, {"right": true}, 40)
	var f2: Dictionary = p.step(DT, {"left": true}, core)
	_check(f2["clip"] == WP.CLIP_TURN and bool(p.last_events["skid"]), "sharp reversal plays Turn and emits skid")
	_steps(p, core, {"left": true}, 30)
	_check(p.clip() == WP.CLIP_WALK, "Walk resumes after the skid one-shot")

	# idle beats over 14 s (covers IdleBlink/IdleLook at the player level)
	p.reset(Vector2(100, 100))
	p.facing = WP.DIR_DOWN
	var idle_seen := {}
	for _i in range(14 * 60):
		p.step(DT, {}, core)
		idle_seen[p.clip()] = true
	_check(idle_seen.has(WP.CLIP_IDLE) and idle_seen.has(WP.CLIP_IDLE_BLINK) and idle_seen.has(WP.CLIP_IDLE_LOOK), "14 s idle plays Idle + IdleBlink + IdleLook on the player")

	# slope: uphill slow, downhill boost, steep climb + Shift never enters Run
	var ramp := _ramp_core(0.8, 500.0)
	var up = _new_player(Vector2(100, 500), ramp)
	_steps(up, ramp, {"up": true}, 180)
	var exp_up: float = 68.0 * (1.0 - 0.26 * 0.8)
	_check(absf(up.locomotion.speed() - exp_up) < 0.3, "uphill (gradient 0.8): speed %.2f ≈ 68 x 0.792 (got %.2f)" % [exp_up, up.locomotion.speed()])
	_check(up.pos.y < 420.0 and up.pos.x == 100.0, "uphill walk moves north on the ramp")
	_check(up.clip() == WP.CLIP_WALK and not up.running_gait, "uphill walk stays Walk")
	_check(up.facing == WP.DIR_UP, "walking north faces Up")
	# height projection: the ramp lifts the sprite up-screen (screen row = y - z)
	_check(float(up.frame_out()["screen_feet"].y) < up.pos.y - 50.0, "height projection: projected screen row y - z sits above ground y (feet row %.1f, ground y %.1f)" % [float(up.frame_out()["screen_feet"].y), up.pos.y])
	var down = _new_player(Vector2(100, 300), ramp)
	_steps(down, ramp, {"down": true}, 100)
	var exp_down: float = 68.0 * (1.0 + 0.08 * 0.8)
	_check(absf(down.locomotion.speed() - exp_down) < 0.3, "downhill (gradient 0.8): speed %.2f ≈ 68 x 1.064 (got %.2f)" % [exp_down, down.locomotion.speed()])
	_check(not down.running_gait, "downhill walk never enters Run")
	_check(down.facing == WP.DIR_DOWN, "walking south faces Down")
	var steep := _ramp_core(1.5, 500.0)
	var sp = _new_player(Vector2(100, 500), steep)
	_steps(sp, steep, {"up": true, "sprint": true}, 120)
	var exp_steep: float = 104.0 * WP.Locomotion.SLOPE_SPEED_MIN   # raw 1-0.26*1.5=0.61 clamps at 0.68
	_check(absf(sp.locomotion.speed() - exp_steep) < 0.5, "steep uphill + Shift: speed %.2f = 104 x 0.68 (slope factor clamps at SLOPE_SPEED_MIN; got %.2f)" % [exp_steep, sp.locomotion.speed()])
	_check(exp_steep < 86.0 and not sp.running_gait and sp.clip() == WP.CLIP_WALK, "steep climb drops back to Walk even with Shift held (top speed 70.7 < 86)")
	_check(absf(sp.locomotion.slope_factor - WP.Locomotion.SLOPE_SPEED_MIN) < 0.01, "steep uphill slope factor settles at SLOPE_SPEED_MIN 0.68")

	# wall: blocked axis, stopped locomotion, braced Walk frame 0 + periodic bumps
	var wall := FakeCore.new()
	wall.cliff_fn = func(x: float, _y: float) -> bool: return x >= 150.0
	var wp = _new_player(Vector2(140, 100), wall)
	_steps(wp, wall, {"right": true}, 120)
	_check(wp.pos.x <= 150.0 + 1e-6 and wp.pos.x >= 147.5, "wall stops the explorer at its face (x=%.2f)" % wp.pos.x)
	_check(not wp.moving, "blocked at the wall is not moving")
	_check(wp.locomotion.speed() == 0.0, "blocked step zeroes the locomotion velocity")
	_check(wp.clip() == WP.CLIP_WALK and wp.frame_index() == 0, "blocked push holds Walk frame 0 (braced pose)")
	var bumps: int = 0
	var x_wall: float = wp.pos.x
	for _i in range(120):
		wp.step(DT, {"right": true}, wall)
		if bool(wp.last_events["bump"]): bumps += 1
	_check(bumps >= 5 and bumps <= 7, "holding into the wall bumps ~every 0.36 s (got %d in 2 s)" % bumps)
	_check(absf(wp.pos.x - x_wall) < 1e-6, "pushing the wall never moves through it")
	# slide along the wall with diagonal input
	_steps(wp, wall, {"right": true, "down": true}, 60)
	_check(wp.pos.x <= 150.0 + 1e-6, "diagonal push keeps x at the wall")
	_check(wp.pos.y > 100.5, "diagonal push slides along the wall in y (y=%.2f)" % wp.pos.y)

	# locked input (seed prompt / typing): no steering, no hop, momentum stopped
	var lp = _new_player(Vector2(100, 100), core)
	_steps(lp, core, {"right": true}, 30)
	var lx: float = lp.pos.x
	lp.step(DT, {"right": true, "jump": true, "locked": true}, core)
	_check(absf(lp.pos.x - lx) < 1e-6, "locked input: no steering")
	_check(lp.jump_z == 0.0 and lp.jump_vel == 0.0, "locked input: no hop")
	_check(lp.locomotion.speed() == 0.0, "locked input: locomotion momentum stopped at once")


# ======================================================================================
# [5] Hop / landing / cliff fall
# ======================================================================================
func _test_player_hop_fall() -> void:
	print("[5] hop / landing / cliff fall arc / hop-off-ledge protection")
	var core := _flat_core()
	var p = _new_player(Vector2(100, 100), core)

	# --- dry hop
	var f0: Dictionary = p.step(DT, {"jump": true}, core)
	_check(p.last_events["takeoff"] == true, "Space press emits takeoff")
	_check(f0["clip"] == WP.CLIP_JUMP_TAKEOFF and int(f0["frame"]) == 0, "hop starts on JumpTakeoff frame 0")
	_check(_approx(p.jump_z, 78.0 * DT, 1e-5), "first hop frame: z = 78 * dt (got %.4f)" % p.jump_z)
	_check(_approx(p.jump_vel, 78.0 - 250.0 * DT, 1e-5), "first hop frame: vel = 78 - g*dt")
	var max_z: float = p.jump_z
	var apex_count: int = 0
	var takeoff_count: int = 1
	var land_events: int = 0
	var land_ev: Variant = null
	var seen: Array = [WP.CLIP_JUMP_TAKEOFF]
	var frames_in_air: int = 1
	var guard: int = 0
	while (p.jump_z > 0.0 or p.jump_vel > 0.0) and guard < 120:
		p.step(DT, {}, core)
		guard += 1
		frames_in_air += 1
		max_z = maxf(max_z, p.jump_z)
		if p.last_events["apex"]: apex_count += 1
		if p.last_events["takeoff"]: takeoff_count += 1
		if p.last_events["landed"] != null:
			land_events += 1
			land_ev = p.last_events["landed"]
		_push_seen_clip(p.anim, seen)
	# Discrete integration (z += v*dt before v -= g*dt) adds v*dt/2 to the continuous v²/2g apex:
	var exp_apex: float = 78.0 * 78.0 / (2.0 * 250.0) + 78.0 * DT * 0.5
	_check(absf(max_z - exp_apex) < 0.08, "hop apex = v²/2g + v*dt/2 = %.3f px discrete (got %.3f)" % [exp_apex, max_z])
	_check(apex_count == 1, "apex event fires once per hop")
	_check(takeoff_count == 1, "no second takeoff while airborne")
	_check(land_events == 1, "exactly one landing event")
	_check(land_ev != null and not bool(land_ev["heavy"]) and float(land_ev["impact"]) >= 0.38 - 1e-6 and float(land_ev["impact"]) <= 0.60 + 1e-6, "hop landing impact in 0.38..0.60, heavy=false (got %s)" % str(land_ev))
	_check(p.jump_z == 0.0 and p.jump_vel == 0.0, "hop ends grounded with zero z/vel")
	_check(frames_in_air >= 36 and frames_in_air <= 40, "airtime ≈ 2*78/250 = 0.624 s (%d frames)" % frames_in_air)
	# keep stepping through the landing recovery until Idle is back
	for _i in range(90):
		p.step(DT, {}, core)
		_push_seen_clip(p.anim, seen)
		if p.clip() == WP.CLIP_IDLE:
			break
	var order_ok: bool = true
	for must in [WP.CLIP_JUMP_TAKEOFF, WP.CLIP_JUMP_RISE, WP.CLIP_JUMP_APEX, WP.CLIP_JUMP_FALL, WP.CLIP_LAND, WP.CLIP_IDLE]:
		if not seen.has(must): order_ok = false
	_check(order_ok, "hop clip sequence includes Takeoff/Rise/Apex/Fall/Land/Idle (%s)" % [str(seen)])
	_check(p.clip() == WP.CLIP_IDLE or p.clip() == WP.CLIP_IDLE_BLINK or p.clip() == WP.CLIP_IDLE_LOOK, "idle resumes after landing")

	# --- mid-air Space press is ignored
	p.reset(Vector2(100, 100))
	p.step(DT, {"jump": true}, core)
	_steps(p, core, {}, 6)
	var vel_before: float = p.jump_vel
	p.step(DT, {"jump": true}, core)
	_check(p.last_events["takeoff"] == false, "second Space press mid-hop does not restart takeoff")
	_check(p.jump_vel < vel_before, "mid-air Space press does not reset vertical velocity (%.2f -> %.2f)" % [vel_before, p.jump_vel])
	_steps(p, core, {}, 60)

	# --- hop refused next to a high wall / cliff face (9 px probe, 10 px clearance)
	var wall := FakeCore.new()
	wall.height_fn = func(x: float, _y: float) -> float: return 20.0 if x > 105.0 else 0.0
	var near = _new_player(Vector2(100, 100), wall)
	near.step(DT, {"jump": true}, wall)
	_check(near.jump_z == 0.0 and near.jump_vel == 0.0, "Space refused within 9 px of a 20 px step (probe radius)")
	var far = _new_player(Vector2(80, 100), wall)
	far.step(DT, {"jump": true}, wall)
	_check(far.jump_z > 0.0, "same wall 25 px away allows the hop")

	# --- depth-damped hops: ankle 0.85, knee 0.65, waist/swim refused
	var ankle_core := _water_core(func(_x: float, _y: float) -> float: return 0.10)
	var ap = _new_player(Vector2(100, 100), ankle_core)
	ap.step(DT, {"jump": true}, ankle_core)
	_check(ap.jump_z > 0.0 and _approx(ap.jump_vel + 250.0 * DT, 78.0 * 0.85, 1e-4), "ankle hop launches at 78 x 0.85 = 66.3")
	var knee_core := _water_core(func(_x: float, _y: float) -> float: return 0.20)
	var kp = _new_player(Vector2(100, 100), knee_core)
	kp.step(DT, {"jump": true}, knee_core)
	_check(kp.jump_z > 0.0 and _approx(kp.jump_vel + 250.0 * DT, 78.0 * 0.65, 1e-4), "knee hop launches at 78 x 0.65 = 50.7")
	var waist_core := _water_core(func(_x: float, _y: float) -> float: return 0.30)
	var wap = _new_player(Vector2(100, 100), waist_core)
	wap.step(DT, {"jump": true}, waist_core)
	_check(wap.jump_z == 0.0 and wap.jump_vel == 0.0, "waist-deep Space does not hop")
	var deep_core := _water_core(func(_x: float, _y: float) -> float: return 0.60)
	var dp = _new_player(Vector2(100, 100), deep_core)
	dp.step(DT, {"jump": true}, deep_core)
	_check(dp.jump_z == 0.0 and dp.jump_vel == 0.0, "deep-water (swimming) Space does not hop")

	# --- hop while sprinting keeps horizontal momentum (airborne ignores ground slowdown)
	var sp = _new_player(Vector2(100, 100), core)
	_steps(sp, core, {"right": true, "sprint": true}, 90)
	var v_before: float = sp.locomotion.speed()
	sp.step(DT, {"right": true, "jump": true}, core)
	var base_x: float = sp.pos.x
	var air_frames: int = 0
	while (sp.jump_z > 0.0 or sp.jump_vel > 0.0) and air_frames < 80:
		sp.step(DT, {"right": true}, core)
		air_frames += 1
	var air_dist: float = sp.pos.x - base_x
	_check(absf(v_before - 104.0) < 0.05, "sprint setup at 104 px/s")
	_check(air_dist > 55.0 and air_dist < 72.0, "hop carries the launch momentum (%.1f px over %d air frames)" % [air_dist, air_frames])
	_check(sp.running_gait, "Run gait survives the hop (sprinting mid-air)")

	# --- cliff: hop off a ledge is refused (slides along), walking off triggers the fall
	var cliff := _cliff_core()
	var cp = _new_player(Vector2(50, 100), cliff)
	cp.step(DT, {"right": true, "jump": true}, cliff)
	var fell_airborne: bool = false
	var lip_x: float = 50.0
	for _i in range(80):
		cp.step(DT, {"right": true}, cliff)
		if cp.jump_z > 0.0 and not cp.fall.is_empty(): fell_airborne = true
		if cp.jump_z == 0.0 and cp.jump_vel == 0.0:
			lip_x = cp.pos.x
			break
	_check(not fell_airborne, "a hop never carries the explorer off a ledge")
	_check(cp.fall.is_empty(), "still on the plateau after the hop")
	_check(lip_x > 55.0 and lip_x < 60.0, "hop stopped at the cliff lip (x=%.2f)" % lip_x)
	# now walk off (grounded): the drop starts
	var fell: bool = false
	for _i in range(40):
		cp.step(DT, {"right": true}, cliff)
		if not cp.fall.is_empty():
			fell = true
			break
	_check(fell, "grounded walking off the ledge starts a cliff fall")
	if not fell:
		return
	var fall_from: Vector2 = cp.fall["from"]
	var fall_landing: Vector2 = cp.fall["landing"]
	var fall_drop: float = maxf(0.0, _cliff_z(fall_from.x) - _cliff_z(fall_landing.x))
	var exp_fall: Dictionary = WP.fall_params(fall_drop)
	_check(fall_drop > 4.0, "cliff drop height %.2f px" % fall_drop)
	_check(_approx(float(cp.fall["duration"]), float(exp_fall["duration"]), 1e-6), "fall duration = clamp(0.20 + tiers*0.055, 0.22, 0.52) = %.4f" % float(cp.fall["duration"]))
	_check(_approx(float(cp.fall["arc_h"]), float(exp_fall["arc_h"]), 1e-6), "fall arc height = min(4 + drop*0.14, 20) = %.3f" % float(cp.fall["arc_h"]))
	_check(_approx(float(cp.fall["t"]), 0.0, 1e-9), "fall starts at t = 0")
	_check(cp.pos == fall_landing, "Explorer.pos already holds the landing point during the fall")
	_check(cp.locomotion.velocity == Vector2.ZERO and cp.locomotion.slope_factor == 1.0 and not cp.locomotion.running, "enter_fall stops locomotion (velocity/slope/gait)")
	_check(cp.jump_z == 0.0 and cp.jump_vel == 0.0 and not cp.moving, "enter_fall clears hop + moving")
	_check(cp.fall["from"] != cp.fall["landing"], "fall from != landing")
	# mid-fall: steering ignored, ground_pose interpolates smoothstep + sine arc
	var arc_h: float = float(cp.fall["arc_h"])
	var duration: float = float(cp.fall["duration"])
	var max_lift: float = 0.0
	var mid_pose_recorded: bool = false
	var mid_pose: Vector3 = Vector3.ZERO
	var pose_before_landing_ok: bool = true
	var pos_const: bool = true
	var landing_event: Variant = null
	var fell_frames: int = 0
	var landing_clips: Array = []
	var g2: int = 0
	while not cp.fall.is_empty() and g2 < 120:
		var gp: Vector3 = cp.ground_pose()
		max_lift = maxf(max_lift, gp.z)
		var tf: float = float(cp.fall["t"]) / duration
		if not mid_pose_recorded and tf > 0.40:
			mid_pose = gp
			mid_pose_recorded = true
		if cp.pos != fall_landing: pos_const = false
		cp.step(DT, {"left": true}, cliff)   # steering input must be ignored during the fall
		fell_frames += 1
		if cp.last_events["landed"] != null:
			landing_event = cp.last_events["landed"]
		if cp.clip() == WP.CLIP_LAND:
			landing_clips.append(cp.frame_index())
		if cp.pos != fall_landing and cp.fall.is_empty(): pos_const = false
		g2 += 1
	_check(cp.fall.is_empty(), "fall completes after %d frames (duration %.3f s ≈ %d frames)" % [g2, duration, int(round(duration / DT))])
	_check(pos_const, "steering and locomotion are ignored during the fall; pos stays at the landing")
	_check(absf(float(g2) * DT - duration) <= DT + 1e-6, "fall lasts its duration")
	_check(landing_event != null and bool(landing_event["heavy"]), "cliff landing is heavy")
	var exp_impact: float = clampf(0.62 + fall_drop / 30.0, 0.62, 1.0)
	_check(landing_event != null and _approx(float(landing_event["impact"]), exp_impact, 1e-5), "heavy impact = clamp(0.62 + drop/30, 0.62, 1.0) = %.3f" % exp_impact)
	_check(max_lift > 1.0 and max_lift <= arc_h + 1e-4, "sine arc lift peaks at arc_h (max %.3f, arc %.3f)" % [max_lift, arc_h])
	_check(mid_pose_recorded and mid_pose.z > arc_h * 0.85, "mid-fall ground_pose lift ≈ arc_h (%.3f)" % mid_pose.z)
	_check(mid_pose_recorded and mid_pose.x > fall_from.x and mid_pose.x < fall_landing.x, "mid-fall position lies between from and landing")
	_check(cp.pos == fall_landing, "pos == landing after touchdown")
	_check(cp.clip() == WP.CLIP_LAND, "heavy touchdown plays the Land squash")
	_check(not cp.swimming and not cp.wading, "still dry (not swimming/wading) on the cliff bottom")
	_steps(cp, cliff, {}, 50)
	_check(cp.clip() == WP.CLIP_IDLE or cp.clip() == WP.CLIP_IDLE_BLINK or cp.clip() == WP.CLIP_IDLE_LOOK, "idle resumes after the heavy landing")
	# can walk away from the landing (left is blocked by the face, right works)
	var lx2: float = cp.pos.x
	_steps(cp, cliff, {"right": true}, 30)
	_check(cp.pos.x > lx2 + 5.0, "can walk away from the cliff-bottom landing")


# ======================================================================================
# [6] Water: posture, speed tiers, wade crop state, damped hops, deep-water touchdown
# ======================================================================================
func _test_player_water() -> void:
	print("[6] water & swimming through the player (posture bands, speed tiers, hop rules, drift)")
	# depth bands along x on flat ground
	var bands := func(x: float, _y: float) -> float:
		if x < 120.0: return 0.0
		if x < 150.0: return 0.20
		if x < 190.0: return 0.35
		return 0.70
	var core := _water_core(bands)
	var p = _new_player(Vector2(100, 100), core)
	var f: Dictionary = p.step(DT, {}, core)
	_check(p.posture == WP.DRY and not p.wading and not p.swimming and p.water_depth == 0.0, "dry start: Dry, water_depth 0")
	_check(f["posture_name"] == "dry" and int(f["wade_rows"]) == 0, "frame_out reports dry, no crop")

	# -> knee band (0.20): speed x0.72
	var crossed_knee: Variant = null
	while p.pos.x < 124.0:
		p.step(DT, {"right": true}, core)
		if crossed_knee == null:
			for e in p.last_fx_events:
				if e["kind"] == "water_step" and bool(e["data"]["run"]):
					crossed_knee = e["data"]
	_check(p.posture == WP.KNEE and p.wading and not p.swimming, "knee band 0.20: Knee, wading (not swimming)")
	_check(absf(p.water_depth - 0.20) < 1e-5, "water_depth 0.20")
	_check(crossed_knee != null and _approx(float(crossed_knee["depth"]), 0.20, 1e-5), "crossing the waterline emits a water_step FX event with depth 0.20")
	_steps(p, core, {"right": true}, 20)
	_check(p.pos.x < 150.0, "still inside the knee band (x=%.2f)" % p.pos.x)
	_check(absf(p.locomotion.speed() - 68.0 * 0.72) < 0.25, "knee-deep speed 68 x 0.72 = 48.96 (got %.2f)" % p.locomotion.speed())
	_check(p.clip() == WP.CLIP_WALK, "knee-deep walking still plays Walk (not Run)")
	_check(WP.submerge_px(p.posture, p.water_depth) == 6, "knee 0.20 crop = 6 rows (round(0.20/0.36*10))")
	_check(int(p.frame_out()["wade_rows"]) == 6, "frame_out wade_rows = 6 while wading")

	# -> waist band (0.35): speed x0.56, Space does nothing
	while p.pos.x < 152.0:
		p.step(DT, {"right": true}, core)
	_steps(p, core, {"right": true}, 15)
	var exp_waist: float = 68.0 * (0.66 - 0.11 * (0.35 - 0.25) / 0.11)
	_check(p.posture == WP.WAIST and p.wading and not p.swimming, "waist band 0.35: Waist, wading")
	_check(absf(p.locomotion.speed() - exp_waist) < 0.4, "waist-deep 0.35 speed 68 x 0.56 = %.2f (got %.2f)" % [exp_waist, p.locomotion.speed()])
	_check(WP.submerge_px(p.posture, p.water_depth) == 10, "waist 0.35 crop = 10 rows")
	p.step(DT, {"right": true, "jump": true}, core)
	_check(p.jump_z == 0.0 and p.jump_vel == 0.0, "waist-deep Space is refused")
	# no dry footstep FX in water: every fx event while in water is a water_* event
	var only_water_fx: bool = true
	for e in p.last_fx_events:
		if not String(e["kind"]).begins_with("water_") and String(e["kind"]) != "land":
			only_water_fx = false
	_check(only_water_fx, "in-water footsteps emit water_step, not dry footstep FX")

	# -> swim band (0.70): ground speed x0.68, Swim clip, shadow hidden, 11-row crop
	while p.pos.x < 191.0:
		p.step(DT, {"right": true}, core)
	_check(p.posture == WP.SWIM and p.swimming and not p.wading, "deep band 0.70: Swim posture, swimming")
	_check(absf(p.water_depth - 0.70) < 1e-5, "water_depth 0.70")
	_steps(p, core, {"right": true}, 40)
	_check(absf(p.locomotion.speed() - 68.0 * 0.68) < 0.3, "swim speed 68 x 0.68 = 46.24 (got %.2f)" % p.locomotion.speed())
	_check(p.clip() == WP.CLIP_SWIM, "moving in deep water plays Swim")
	_check(int(p.frame_out()["wade_rows"]) == 11, "floating crops 11 rows (FLOAT_SUBMERGE_PX)")
	p.step(DT, {"right": true, "jump": true}, core)
	_check(p.jump_z == 0.0 and p.jump_vel == 0.0, "Space while swimming is refused")
	var swim_ev: Variant = null
	for _i in range(40):
		p.step(DT, {"right": true}, core)
		for e in p.last_fx_events:
			if e["kind"] == "water_stroke":
				swim_ev = e["data"]
				break
		if swim_ev != null: break
	_check(swim_ev != null and int(swim_ev["side"]) >= 0, "swim strokes emit water_stroke FX events")
	# stop: tread water (SwimIdle), still swimming
	_steps(p, core, {}, 45)
	_check(p.swimming and p.clip() == WP.CLIP_SWIM_IDLE, "stopping in deep water treads (SwimIdle)")
	_check(p.locomotion.speed() == 0.0, "treading speed 0")
	# fast swim (Shift): 104 x 0.68, never Run gait
	_steps(p, core, {"right": true, "sprint": true}, 90)
	_check(absf(p.locomotion.speed() - 104.0 * 0.68) < 0.4, "fast swim 104 x 0.68 = 70.72 (got %.2f)" % p.locomotion.speed())
	_check(not p.running_gait and p.clip() == WP.CLIP_SWIM, "swimming keeps the Swim clip (no Run gait)")
	# exit back to the knee band: swimming stops as soon as grounded in shallow water
	p.reset(Vector2(160, 100))
	_steps(p, core, {"right": true}, 90)
	_check(p.pos.x > 190.0 and p.swimming, "crossed into deep water from the waist band")
	p.reset(Vector2(185, 100))
	_steps(p, core, {"left": true}, 30)
	_check(p.pos.x < 190.0 and p.posture == WP.WAIST and not p.swimming and p.wading, "leaving deep water returns to wading")

	# --- ankle/knee hop damped by depth, then hop from knee water across into deep water
	var knee_deep := _water_core(func(x: float, _y: float) -> float: return 0.20 if x < 175.0 else 0.70)
	var hp = _new_player(Vector2(168, 100), knee_deep)
	hp.step(DT, {}, knee_deep)
	_check(hp.posture == WP.KNEE and hp.wading, "setup: standing knee-deep at x=168")
	var hf: Dictionary = hp.step(DT, {"right": true, "jump": true}, knee_deep)
	_check(hp.jump_z > 0.0 and hp.last_events["takeoff"] == true, "knee-deep hop launches")
	_check(_approx(hp.jump_vel + 250.0 * DT, 78.0 * 0.65, 1e-4), "knee hop damped: launch 50.7 px/s")
	var deep_air_ok: bool = false
	var saw_land_clip: bool = false
	var touchdown_landed_event: bool = false
	var touchdown_frames: int = 0
	var guard: int = 0
	while (hp.jump_z > 0.0 or hp.jump_vel > 0.0) and guard < 120:
		var was_air: bool = hp.jump_z > 0.0 or hp.jump_vel > 0.0
		hp.step(DT, {"right": true}, knee_deep)
		guard += 1
		if hp.jump_z > 0.0 and hp.pos.x >= 175.0 and hp.posture == WP.SWIM and not hp.swimming and not hp.wading and absf(hp.water_depth - 0.70) < 1e-5:
			deep_air_ok = true
		if hp.clip() == WP.CLIP_LAND: saw_land_clip = true
		if was_air and hp.jump_z == 0.0 and hp.jump_vel == 0.0:
			touchdown_frames += 1
			if hp.last_events["landed"] != null: touchdown_landed_event = true
	_check(deep_air_ok, "airborne over deep water: posture Swim + water_depth 0.70, but swimming/wading false (jump clips own the body)")
	_check(hp.pos.x >= 175.0, "hop carried the explorer across the deep boundary (x=%.2f)" % hp.pos.x)
	_check(touchdown_frames == 1, "exactly one touchdown frame")
	_check(hp.swimming and hp.posture == WP.SWIM, "touchdown in deep water enters the swim state immediately")
	_check(hp.clip() == WP.CLIP_SWIM or hp.clip() == WP.CLIP_SWIM_IDLE, "deep-water touchdown plays Swim/SwimIdle")
	_check(not saw_land_clip, "deep-water touchdown never plays the dry Land squash")
	_check(not touchdown_landed_event, "deep-water touchdown suppresses the landing event (no dry landing FX)")

	# --- water depth -1 (unimplemented) and cores without water queries count as dry
	var neg := FakeCore.new()
	neg.water_fn = func(_x: float, _y: float) -> float: return -1.0
	var np = _new_player(Vector2(100, 100), neg)
	np.step(DT, {"right": true}, neg)
	_check(np.posture == WP.DRY and not np.wading and np.water_depth == 0.0, "water_depth_at() = -1 counts as dry (0 depth)")
	var lp = _new_player(Vector2(100, 100), MinCore.new())
	lp.step(DT, {"right": true}, MinCore.new())
	_check(lp.posture == WP.DRY and not lp.wading and np.water_depth == 0.0, "core without water_depth_at runs dry")

	# --- optional current drift (water_flow_at hook): gross + grounded only
	var flow_core := FakeCore.new()
	flow_core.water_fn = func(_x: float, _y: float) -> float: return 0.20
	flow_core.flow_fn = func(_x: float, _y: float) -> Vector3: return Vector3(1.0, 0.0, 0.8)
	var fp = _new_player(Vector2(130, 100), flow_core)
	fp.step(DT, {}, flow_core)
	var fx0: float = fp.pos.x
	_steps(fp, flow_core, {}, 60)
	var exp_drift: float = 34.0 * 0.8 * (0.18 + 0.28 * (0.20 / 0.36))
	_check(absf((fp.pos.x - fx0) - exp_drift) < 0.25, "current drift in knee water: %.2f px/s expected ≈ %.2f (got %.2f)" % [exp_drift, exp_drift, fp.pos.x - fx0])
	_check(fp.wading, "still wading while drifting")
	_check(fp.locomotion.speed() == 0.0, "drift never accumulates in the locomotion velocity")
	var flow_dry := FakeCore.new()
	flow_dry.flow_fn = func(_x: float, _y: float) -> Vector3: return Vector3(1.0, 0.0, 0.8)
	var fd = _new_player(Vector2(100, 100), flow_dry)
	_steps(fd, flow_dry, {}, 30)
	_check(fd.pos.x == 100.0, "dry land is never pushed by a current")
	# locked input disables drift too
	var fl = _new_player(Vector2(130, 100), flow_core)
	_steps(fl, flow_core, {"locked": true}, 30)
	_check(fl.pos.x == 130.0, "locked (typing) disables current drift")
	# airborne over water: no drift while hopping
	var fa = _new_player(Vector2(130, 100), flow_core)
	fa.step(DT, {"jump": true}, flow_core)
	var ax: float = fa.pos.x
	_steps(fa, flow_core, {}, 8)
	_check(absf(fa.pos.x - ax) < 1e-6, "no current drift while airborne (grounded-only rule)")
	_steps(fa, flow_core, {}, 60)


# ======================================================================================
# [7] WorldCore contract: move_explorer orchestration + normalisation
# ======================================================================================
func _test_core_contract() -> void:
	print("[7] WorldCore contract (move_explorer orchestration, drops, solid hook, normalisation)")
	# move_explorer: full clean step → exactly one call per frame, allow_fall passed true
	var mc = MoveCore.new()
	var p = _new_player(Vector2(100, 100), mc)
	for _i in range(30):
		p.step(DT, {"right": true}, mc)
	_check(mc.calls.size() == 30, "clean direct steps: one move_explorer() call per frame (%d calls / 30 frames)" % mc.calls.size())
	var c0: Dictionary = mc.calls[0]
	_check(_approx(float(c0["x"]), 100.0) and _approx(float(c0["y"]), 100.0), "move_explorer called with the feet position")
	_check(float(c0["dx"]) > 0.0 and float(c0["dy"]) == 0.0, "move_explorer called with (dx, dy) of the momentum step")
	_check(c0["opts"] is Dictionary and bool(c0["opts"].get("allow_fall", false)) == true, "opts.allow_fall = true (the drop filter lives in WorldPlayer like runtime.rs)")
	var moved_x: float = p.pos.x - 100.0
	_check(moved_x > 15.0, "position advanced through move_explorer results (x=%.2f)" % p.pos.x)
	_check(p.clip() == WP.CLIP_WALK, "animation driven normally from core results")
	# partial (clipped) steps engage the y-then-x + steering fan: 6 calls per frame
	var mc2 = MoveCore.new()
	mc2.mode = "partial"
	var p2 = _new_player(Vector2(100, 100), mc2)
	p2.step(DT, {"right": true}, mc2)
	# 1 direct + 1 unrotated fan candidate + 4 rotated candidates x (direct + y-then-x = 2 calls) = 14
	_check(mc2.calls.size() == 14, "clipped direct step (< 0.90 of the step) tries the steering fan in both axis orders: 14 calls (got %d)" % mc2.calls.size())
	var best_ok: bool = true
	for c in mc2.calls:
		if c["opts"] is Dictionary and not bool(c["opts"].get("allow_fall", false)): best_ok = false
	_check(best_ok, "every fan candidate also passes allow_fall = true; drops are filtered by the scoring layer")
	var p2x0: float = p2.pos.x
	_steps(p2, mc2, {"right": true}, 30)
	_check(p2.pos.x > p2x0 + 1.0, "partial steps still advance (best progress wins)")
	# Every frame holds half the integrated step: equilibrium v = 34*k / (0.5*(1+k)), k = 1-exp(-18*dt) → ~14 px/s
	var k_acc: float = 1.0 - exp(-18.0 * DT)
	var exp_partial_speed: float = 34.0 * k_acc / (0.5 * (1.0 + k_acc))
	_check(absf(p2.locomotion.speed() - exp_partial_speed) < 0.6, "confirm_walk fits velocity to the clipped actual step (equilibrium ≈ %.2f, got %.2f)" % [exp_partial_speed, p2.locomotion.speed()])

	# zero-mode core: direct step fully blocked (pos = from) → fan, no movement, braced Walk
	var mc3 = MoveCore.new()
	mc3.mode = "zero"
	var p3 = _new_player(Vector2(100, 100), mc3)
	_steps(p3, mc3, {"right": true}, 5)
	_check(p3.pos == Vector2(100, 100), "fully blocked core never moves the explorer")
	_check(not p3.moving and p3.clip() == WP.CLIP_WALK and p3.frame_index() == 0, "blocked push: not moving, braced Walk frame 0")

	# drop returned by move_explorer: rejected while airborne, accepted at touchdown
	var mc4 = MoveCore.new()
	mc4.mode = "drop"
	mc4.drop_x = 120.0
	var p4 = _new_player(Vector2(112, 100), mc4)
	p4.step(DT, {"right": true, "jump": true}, mc4)
	_check(p4.fall.is_empty() and p4.jump_z > 0.0, "drop from move_explorer is rejected during a Space hop")
	var fell_midair: bool = false
	var fell_on_touchdown: bool = false
	var g4: int = 0
	while p4.fall.is_empty() and g4 < 120:
		var was_air: bool = p4.jump_z > 0.0 or p4.jump_vel > 0.0
		p4.step(DT, {"right": true}, mc4)
		g4 += 1
		if not p4.fall.is_empty():
			if p4.jump_z > 0.0: fell_midair = true
			if was_air and p4.jump_z == 0.0: fell_on_touchdown = true
	_check(not fell_midair, "no drop is accepted while the hop is still in the air (jump_z > 0)")
	_check(fell_on_touchdown, "the drop is accepted on the touchdown frame (landing frame resolves grounded walking, runtime.rs:2361)")
	_check(not p4.fall.is_empty(), "grounded walk accepts the core's drop")
	if not p4.fall.is_empty():
		_check(p4.fall["landing"] == Vector2(122.0, 100.0), "FallState.landing = move_explorer drop.landing")
		_check(float(p4.fall["from"].x) <= 120.0 and float(p4.fall["from"].x) > 117.0, "FallState.from = pre-drop feet position at the lip (x=%.2f)" % float(p4.fall["from"].x))
		_check(p4.pos == Vector2(122.0, 100.0), "pos = landing during the fall")
		_check(_approx(float(p4.fall["duration"]), 0.22, 1e-6) and _approx(float(p4.fall["arc_h"]), 4.0, 1e-6), "flat drop (0 px height): duration 0.22, arc 4.0")
		var completion_landed: Variant = null
		var g5: int = 0
		while not p4.fall.is_empty() and g5 < 60:
			p4.step(DT, {}, mc4)
			g5 += 1
		completion_landed = p4.last_events["landed"]
		_check(p4.fall.is_empty() and completion_landed != null and bool(completion_landed["heavy"]), "fall completes with a heavy landing event on its last frame")
		_check(completion_landed != null and _approx(float(completion_landed["impact"]), 0.62, 1e-5), "flat cliff drop: heavy impact 0.62 (drop_px 0)")

	# normalisation shapes
	var n1: Dictionary = WP.normalize_outcome({"x": 1.0, "y": 2.0, "drop": null}, Vector2(5, 5))
	_check(n1["pos"] == Vector2(1, 2) and n1["drop"] == null, "normalize: {x, y, drop: null}")
	var n2: Dictionary = WP.normalize_outcome({"x": 1.0, "y": 2.0, "drop": {"from": Vector2(0, 0.5), "landing": Vector2(3, 4)}}, Vector2(5, 5))
	_check(n2["drop"] != null and n2["drop"]["from"] == Vector2(0, 0.5) and n2["drop"]["landing"] == Vector2(3, 4), "normalize: {x, y, drop: {from, landing}}")
	var n3: Dictionary = WP.normalize_outcome({"x": 1.0, "y": 2.0, "drop": Vector2(7, 8)}, Vector2(5, 5))
	_check(n3["drop"] != null and n3["drop"]["from"] == Vector2(5, 5) and n3["drop"]["landing"] == Vector2(7, 8), "normalize: bare Vector2 drop uses the caller's from")
	var n4: Dictionary = WP.normalize_outcome({"x": 1.0, "y": 2.0, "drop": {"landing": [9, 10], "from": [1, 2]}}, Vector2(5, 5))
	_check(n4["drop"] != null and n4["drop"]["from"] == Vector2(1, 2) and n4["drop"]["landing"] == Vector2(9, 10), "normalize: array drop coordinates")
	var n5: Dictionary = WP.normalize_outcome({"pos": Vector2(4, 4)}, Vector2(5, 5))
	_check(n5["pos"] == Vector2(4, 4) and n5["drop"] == null, "normalize: {pos}")
	var n6: Dictionary = WP.normalize_outcome({}, Vector2(5, 5))
	_check(n6["pos"] == Vector2(5, 5) and n6["drop"] == null, "normalize: empty dictionary stays at from")
	var n7: Dictionary = WP.normalize_outcome(null, Vector2(5, 5))
	_check(n7["pos"] == Vector2(5, 5), "normalize: null stays at from")
	var n8: Dictionary = WP.normalize_outcome({"x": 1.0, "y": 2.0, "drop": {"from": Vector2(0, 0)}}, Vector2(5, 5))
	_check(n8["drop"] == null, "normalize: malformed drop without landing is ignored")

	# optional solid_blocked hook (prop footprints): entry refused at the footprint edge
	var sc := FakeCore.new()
	# Hook semantics (same as Bevy's solid_blocked): destination inside a footprint blocks
	# the move, unless the move starts inside that same footprint (walking out is allowed).
	sc.solid_fn = func(x0: float, _y0: float, x1: float, _y1: float) -> bool:
		var dest_in: bool = x1 >= 120.0 and x1 < 130.0
		var from_in: bool = x0 >= 120.0 and x0 < 130.0
		return dest_in and not from_in
	var ps = _new_player(Vector2(100, 100), sc)
	_steps(ps, sc, {"right": true}, 120)
	_check(ps.pos.x < 120.0, "solid prop footprint (solid_blocked hook) blocks entry (x=%.2f)" % ps.pos.x)
	_check(ps.pos.x > 117.0, "stops just before the footprint")
	# stepping out of a footprint is allowed (hook only blocks destinations inside)
	var ps2 = _new_player(Vector2(125, 100), sc)
	_steps(ps2, sc, {"right": true}, 40)
	_check(ps2.pos.x > 130.0, "moving out of a footprint is allowed (x=%.2f)" % ps2.pos.x)


# ======================================================================================
# [8] Atlas regions + node visuals (snapping, wade crop, tint, shadow)
# ======================================================================================
func _test_visuals() -> void:
	print("[8] atlas region math, sprite snapping, wade crop, submerged tint, shadow")
	_check(WP.CLIP_NAMES == PlayerArt.ANIM_NAMES, "clip list matches player_art.ANIM_NAMES")
	_check(WP.ANIM_FRAMES == PlayerArt.ANIM_FRAMES, "frame counts match player_art.ANIM_FRAMES")
	_check(WP.CLIP_COUNT == 13, "13 clips")

	# all 312 atlas cells: Rect2(col*20, (clip*8 + dir)*32, 20, 32)
	var cells_ok: bool = true
	var cell_count: int = 0
	for c in range(13):
		for d in range(8):
			var row: int = c * 8 + d
			for fi in range(int(WP.ANIM_FRAMES[c])):
				var r: Rect2 = WP.atlas_region(c, d, fi)
				if r != Rect2(fi * 20, row * 32, 20, 32): cells_ok = false
				cell_count += 1
	_check(cells_ok and cell_count == 312, "all 312 clip/dir/frame cells = Rect2(col*20, (clip*8+dir)*32, 20, 32)")
	_check(WP.atlas_region(WP.CLIP_IDLE, 0, 0) == Rect2(0, 0, 20, 32), "Idle/down/frame 0 = (0,0,20,32)")
	_check(WP.atlas_region(WP.CLIP_WALK, 6, 5) == Rect2(100, 960, 20, 32), "Walk/right/frame 5 = (100, 960, 20, 32)")
	_check(WP.atlas_region(WP.CLIP_SWIM, 7, 5) == Rect2(100, 3296, 20, 32), "Swim/down_right/frame 5 = (100, 3296, 20, 32)")
	_check(WP.atlas_region(WP.CLIP_WALK, 0, 6) == Rect2(0, 768, 20, 32), "frame index wraps modulo clip frame count")
	_check(WP.atlas_region(WP.CLIP_SWIM, 0, 5) == Rect2(100, 3072, 20, 32), "Swim/down/frame 5 = (100, 3072, 20, 32)")
	_check(WP.clip_frame_count(WP.CLIP_IDLE) == 4 and WP.clip_frame_count(WP.CLIP_SWIM) == 6 and WP.clip_frame_count(WP.CLIP_JUMP_APEX) == 1, "clip_frame_count matches the table")

	# manifest-driven path (pack atlas present in tests/golden/player or assets/player)
	var manifest: Dictionary = PlayerArt.load_manifest()
	if not manifest.is_empty():
		var same: bool = true
		for c in range(13):
			for d in range(8):
				for fi in [0, int(WP.ANIM_FRAMES[c]) - 1]:
					var a: Rect2 = PlayerArt.frame_region(manifest, str(WP.CLIP_NAMES[c]), d, fi)
					var b: Rect2 = WP.atlas_region(c, d, fi)
					if a != b: same = false
		_check(same, "player_art.frame_region(manifest) == WorldPlayer.atlas_region (13 clips x 8 dirs x first/last frame)")
		_check(PlayerArt.cell_size(manifest) == Vector2i(20, 32), "manifest cell size 20x32")
		_check(PlayerArt.atlas_grid(manifest)["rows"] == 104, "manifest atlas has 104 rows (13 clips x 8 dirs)")
	else:
		print("  (pack manifest absent - manifest region checks skipped)")

	# --- node visuals on dry flat ground: camera-relative snapping
	var core := _flat_core()
	var p = _new_player(Vector2(100.2, 200.7), core)
	p.camera_snapped = Vector2(80, 190)
	p.sync_visuals()
	var f: Dictionary = p.frame_out()
	# flat z=0: projected row 200.7; cam (80,190) → rel (20.2, 10.7) → rounds (20, 11) → (100, 201)
	_check(f["screen_feet"] == Vector2(100, 201), "camera-relative snapping: x = cam + round(20.2) = 100, y = cam + round(10.7) = 201 (got %s)" % [f["screen_feet"]])
	_check(f["ground_feet"] == Vector2(100, 201), "ground_feet equals screen_feet with no lift")
	_check(p.position == Vector2(100, 201), "node position = snapped projected feet (100, 201)")
	_check(p.position + p.body.position == Vector2(90, 169), "body top-left = feet + (-10, -32) = (90, 169)")
	_check(p.body.region_rect == WP.atlas_region(WP.CLIP_IDLE, WP.DIR_DOWN, p.frame_index()), "body region = Idle/down frame 0")
	_check(p.submerged.visible == false, "submerged slice hidden on dry land")
	_check(p.shadow.visible == false, "contact shadow hidden by default (Bevy world sync_visuals)")
	_check(p.body.visible == p.atlas_ready(), "body visible only when the atlas loaded")
	_check(p.atlas_ready() == (not manifest.is_empty() and PlayerArt.atlas_texture(manifest) != null), "atlas_ready mirrors manifest + atlas.png availability")
	if p.atlas_ready():
		_check(p.body.texture.get_size() == Vector2(120, 3328), "atlas texture 120x3328")
		_check(p.body.texture_filter == CanvasItem.TEXTURE_FILTER_NEAREST, "body uses nearest filtering")
		_check(p.submerged.texture == p.body.texture, "submerged slice shares the atlas texture")
		_check(p.body.region_rect == PlayerArt.frame_region(manifest, "Idle", 0, p.frame_index()), "node region comes from player_art.frame_region")
		_check(p.shadow.texture != null, "shadow sprite has a contact-shadow texture")
	else:
		_check(true, "pack atlas absent (optional): atlas pixel checks skipped")
	# no camera: absolute rounding (half away from zero)
	p.camera_snapped = Vector2.ZERO
	p.pos = Vector2(100.5, 200.49)
	p.sync_visuals()
	_check(p.frame_out()["screen_feet"] == Vector2(101, 200), "no camera: round(100.5)=101, round(200.49)=200 (got %s)" % [p.frame_out()["screen_feet"]])

	# facing + frame → region row
	p.reset(Vector2(100, 100))
	p.step(DT, {"left": true}, core)
	p.camera_snapped = Vector2.ZERO
	p.sync_visuals()
	_check(p.facing == WP.DIR_LEFT, "moving left faces Left")
	_check(p.body.region_rect == WP.atlas_region(p.clip(), WP.DIR_LEFT, p.frame_index()), "body region follows facing (Walk/left row 3*8+2=26 → y 832)")
	_check(p.body.region_rect.position.y == 832.0, "Walk/left row y = 832")

	# --- wade crop at waist depth 0.35 (10 rows)
	var wcore := _water_core(func(_x: float, _y: float) -> float: return 0.35)
	var wp = _new_player(Vector2(100, 100), wcore)
	var wf: Dictionary = wp.step(DT, {}, wcore)
	_check(wp.posture == WP.WAIST and wp.wading, "waist water 0.35: wading")
	_check(int(wf["wade_rows"]) == 10, "waist 0.35 crops 10 rows")
	var wreg: Rect2 = WP.atlas_region(int(wf["clip"]), int(wf["facing"]), int(wf["frame"]))
	_check(wp.body.region_rect == Rect2(wreg.position.x, wreg.position.y, 20, 22), "main cell cropped to 20 x (32 - 10 = 22)")
	_check(wp.position + wp.body.position == Vector2(float(wf["screen_feet"].x) - 10.0, float(wf["screen_feet"].y) - 22.0), "cropped body bottom-centre pinned at the feet row (sinks 10 px)")
	_check(wp.body.position == Vector2(-10, -22), "body child offset (-10, -22) relative to the node")
	if wp.atlas_ready():
		_check(wp.submerged.visible, "submerged silhouette visible while wading")
	else:
		_check(not wp.submerged.visible, "no pack atlas: submerged sprite hidden, crop geometry still computed")
	_check(wp.submerged.region_rect == Rect2(wreg.position.x, wreg.position.y + 22.0, 20, 10), "submerged slice = the hidden bottom 10 rows of the same frame")
	_check(wp.position + wp.submerged.position == Vector2(float(wf["screen_feet"].x) - 10.0, float(wf["screen_feet"].y) + 1.0), "submerged slice top-centre anchored 1 px below the feet row")
	_check(wp.submerged.position == Vector2(-10, 1), "submerged child offset (-10, +1) relative to the node")
	_check(wp.submerged.modulate == Color8(27, 138, 184, 150), "submerged tint = MID colour at alpha 150 for depth 0.35 (got %s)" % [str(wp.submerged.modulate)])
	_check(wp.frame_out()["tint"] == Color(27.0 / 255.0, 138.0 / 255.0, 184.0 / 255.0, 150.0 / 255.0), "frame_out tint = submerged colour (alpha 150/255)")
	wp.show_contact_shadow = true
	wp.sync_visuals()
	_check(wp.shadow.visible, "contact shadow opt-in shows while wading")
	wp.step(DT, {"jump": true}, wcore)
	_check(wp.jump_z == 0.0, "waist hop refused (crop remains)")

	# --- deep water float: 11 rows, SwimIdle, DEEP tint, shadow hidden while swimming
	var dcore := _water_core(func(_x: float, _y: float) -> float: return 0.70)
	var dp = _new_player(Vector2(100, 100), dcore)
	dp.show_contact_shadow = true
	var df: Dictionary = dp.step(DT, {}, dcore)
	_check(dp.posture == WP.SWIM and dp.swimming and int(df["wade_rows"]) == 11, "deep water 0.70: swimming, crops 11 rows")
	_check(dp.body.region_rect.size == Vector2(20, 21), "floating body cell = 20 x (32 - 11 = 21)")
	_check(dp.submerged.visible == dp.atlas_ready() and dp.submerged.region_rect.size == Vector2(20, 11), "floating submerged slice = 20 x 11 (visible when the atlas loaded)")
	_check(dp.submerged.modulate == Color8(20, 80, 144, 150), "swim tint DEEP at alpha 150 (got %s)" % [str(dp.submerged.modulate)])
	_check(not dp.shadow.visible, "contact shadow hides while swimming (opt-in or not)")
	_check(df["clip"] == WP.CLIP_SWIM_IDLE, "idle floating plays SwimIdle")
	# airborne over deep water: full cell, no crop, no submerged slice
	var ap = _new_player(Vector2(100, 100), dcore)
	ap.jump_z = 4.0
	ap.jump_vel = -20.0
	ap.sync_visuals()
	_check(int(ap.frame_out()["wade_rows"]) == 0 and not ap.submerged.visible, "airborne over water shows the full 20x32 cell (no crop, no tinted slice)")

	# --- hop lift: sprite rises, shadow stays on the ground, shadow level by lift
	var hp = _new_player(Vector2(100, 100), core)
	hp.show_contact_shadow = true
	hp.camera_snapped = Vector2.ZERO
	hp.jump_z = 4.0
	hp.sync_visuals()
	var hf: Dictionary = hp.frame_out()
	_check(hf["screen_feet"] == Vector2(100, 96), "lift 4: sprite feet row = round(100 - 4) = 96")
	_check(hf["ground_feet"] == Vector2(100, 100), "shadow row stays on the ground (100)")
	_check(int(hf["shadow_level"]) == 1 and hp.shadow.texture.get_size() == Vector2(14, 5), "lift 4 uses the 14x5 shadow")
	_check(hp.position + hp.shadow.position == Vector2(100, 101), "shadow centre = (feet x, ground row + 1) in world screen space")
	_check(hp.position == Vector2(100, 96) and hp.shadow.position == Vector2(0, 5), "lift 4: node at (100, 96), shadow offset (0, +5) back down to the ground row")
	hp.jump_z = 9.0
	hp.sync_visuals()
	_check(int(hp.frame_out()["shadow_level"]) == 2 and hp.shadow.texture.get_size() == Vector2(10, 4), "lift 9 uses the 10x4 shadow")
	hp.jump_z = 0.0
	hp.sync_visuals()
	_check(int(hp.frame_out()["shadow_level"]) == 0 and hp.shadow.texture.get_size() == Vector2(18, 6), "lift 0 back to the 18x6 shadow")
	# shadow textures count + sizes
	_check(hp._shadow_textures.size() == 3 and hp._shadow_textures[0].get_size() == Vector2(18, 6)
		and hp._shadow_textures[1].get_size() == Vector2(14, 5) and hp._shadow_textures[2].get_size() == Vector2(10, 4),
		"3 contact-shadow textures 18x6 / 14x5 / 10x4 (from player_art.shadow_textures)")

	# --- height projection: sprite row = round(y - z - lift) on a ramp
	var ramp := _ramp_core(1.0, 500.0)
	var rp = _new_player(Vector2(100, 480), ramp)
	rp.camera_snapped = Vector2.ZERO
	rp.sync_visuals()
	# ground z at y=480 is 20 → projected row 460; sprite feet round(460) = 460
	_check(rp.frame_out()["screen_feet"] == Vector2(100, 460), "ramp projection: feet row = y - z = 480 - 20 = 460 (got %s)" % [rp.frame_out()["screen_feet"]])
	_check(rp.frame_out()["ground_feet"] == Vector2(100, 460), "shadow row = y - z as well")
	_check(absf(rp.camera_target(ramp).y - 460.0) < 1e-6, "camera_target = (x, y - z)")
	# camera-relative snapping with a height offset: cam (90, 450): rel = (10, 10) → (100, 460)
	rp.camera_snapped = Vector2(90, 450)
	rp.sync_visuals()
	_check(rp.frame_out()["screen_feet"] == Vector2(100, 460), "camera-relative snapping includes the height projection")


# ======================================================================================
# [9] Camera — port of src/smooth_terrain/camera.rs tests + CameraRig + integration
# ======================================================================================
func _run_to_rest(fs, target: Vector2, zoom_scale: float, seconds: float) -> void:
	var steps: int = int(round(seconds * 60.0))
	for _i in range(steps):
		fs.step(DT, target, zoom_scale)


func _trailing_virtual_px(zoom_scale: float) -> float:
	var fs = WC.FollowState.new(Vector2.ZERO, zoom_scale)
	var target := Vector2.ZERO
	for _i in range(180):
		target.y += 200.0 / 60.0
		fs.step(DT, target, zoom_scale)
	return (target.y - fs.focus.y) / zoom_scale


func _simulate_climb_drift(dt: float) -> Vector2:
	var fs = WC.FollowState.new(Vector2.ZERO, 1.0)
	var steps: int = int(round(2.0 / dt))
	var target := Vector2.ZERO
	for _i in range(steps):
		target += Vector2(90.0, -150.0) * dt
		fs.step(dt, target, 1.0)
	return fs.focus - target


func _test_camera() -> void:
	print("[9] WorldCamera (camera.rs FollowState tests + CameraRig zoom/follow + integration)")
	var FS = WC.FollowState
	var bias: float = FS.CAMERA_Y_BIAS
	var deadband: float = FS.VERTICAL_DEADBAND
	var leash_y: float = FS.LEASH_Y

	# ---- critically_damped_spring_is_frame_rate_independent
	var slow_x: float = 100.0
	var slow_v: float = 0.0
	for _i in range(30):
		var r: Vector2 = WC.critically_damped(slow_x, slow_v, 0.0, 0.13, 1.0 / 30.0)
		slow_x = r.x
		slow_v = r.y
	var fast_x: float = 100.0
	var fast_v: float = 0.0
	for _i in range(144):
		var r2: Vector2 = WC.critically_damped(fast_x, fast_v, 0.0, 0.13, 1.0 / 144.0)
		fast_x = r2.x
		fast_v = r2.y
	_check(absf(slow_x - fast_x) < 1.0e-3, "spring: 30 Hz and 144 Hz converge identically (%.5f vs %.5f)" % [slow_x, fast_x])
	_check(slow_x >= 0.0, "spring: no overshoot past the target")

	# ---- follows_projected_climb_and_rests_within_the_bias_band
	var fs = FS.new(Vector2.ZERO, 1.0)
	var target := Vector2.ZERO
	for _i in range(120):
		target.y -= 136.0 / 60.0
		fs.step(DT, target, 1.0)
	var mid_offset: float = absf(target.y - fs.focus.y)
	_check(mid_offset <= leash_y + 0.01, "climb (projected 136 px/s) stays inside the vertical leash: %.2f" % mid_offset)
	_check(fs.focus.y < target.y + bias, "camera sits above the ground-plane position, following -z")
	_run_to_rest(fs, target, 1.0, 2.0)
	var rest_offset: float = target.y - fs.focus.y
	_check(rest_offset >= bias - deadband - 0.05 and rest_offset <= bias + deadband + 0.05, "after a climb rest offset in bias±deadband (got %.3f)" % rest_offset)

	# ---- vertical_deadband_absorbs_small_height_steps
	var start := Vector2(40, 120)
	var fd = FS.new(start, 1.0)
	var settled: Vector2 = fd.focus
	var nudged := start + Vector2(0, -4)
	for _i in range(60):
		fd.step(DT, nudged, 1.0)
	_check(fd.focus == settled, "a 4 px vertical step stays inside the 8 px deadband (camera still)")
	var much_higher := start + Vector2(0, -20)
	_run_to_rest(fd, much_higher, 1.0, 2.0)
	_check(absf(much_higher.y - fd.focus.y) <= bias + deadband + 0.1, "a 20 px climb is followed within bias+deadband")
	_check(fd.focus.y < start.y - 10.0, "a real climb moves the camera up-screen (%.2f)" % fd.focus.y)

	# ---- cliff_drop_is_followed_without_losing_the_player_or_overshooting
	var plateau: float = 100.0
	var c_start := Vector2(200, 300 - plateau)
	var cf = FS.new(c_start, 1.0)
	var c_target := c_start
	var fall_px: float = 168.0
	var fall_steps: int = 21
	var max_offset: float = 0.0
	var leash_ok: bool = true
	for i in range(1, fall_steps + 1):
		var t: float = float(i) / float(fall_steps)
		var eased: float = t * t * (3.0 - 2.0 * t)
		c_target.y = c_start.y + fall_px * eased
		cf.step(DT, c_target, 1.0)
		var offset: float = c_target.y - cf.focus.y
		max_offset = maxf(max_offset, absf(offset))
		if absf(offset) > leash_y + 0.01: leash_ok = false
	_check(leash_ok, "168 px cliff drop keeps the player inside the vertical leash (max %.2f)" % max_offset)
	_check(cf.focus.y > c_start.y + 80.0, "camera travels down with the fall (focus y %.2f, start %.2f)" % [cf.focus.y, c_start.y])
	_check(max_offset > 10.0, "a 168 px drop visibly stretches the camera (max %.2f)" % max_offset)
	_run_to_rest(cf, c_target, 1.0, 2.0)
	var c_rest: float = c_target.y - cf.focus.y
	_check(c_rest >= bias - deadband - 0.05 and c_rest <= bias + deadband + 0.05, "after landing the player rests in the bias band (got %.3f)" % c_rest)
	var c_settled: Vector2 = cf.focus
	for _i in range(30):
		cf.step(DT, c_target, 1.0)
	_check((cf.focus - c_settled).length() < 0.01, "camera settles without residual oscillation")

	# ---- look_ahead_leads_motion_and_decays_after_stopping
	var lf = FS.new(Vector2.ZERO, 1.0)
	var l_target := Vector2.ZERO
	for _i in range(120):
		l_target.x += 104.0 / 60.0
		lf.step(DT, l_target, 1.0)
	var lead_x: float = lf.focus.x - l_target.x
	_check(lead_x > 2.0, "sprint look-ahead leads the player (%.2f px)" % lead_x)
	_check(lead_x <= FS.LOOK_AHEAD_MAX_X + 0.01, "horizontal lead stays capped at 24 px (%.2f)" % lead_x)
	var velocity_before: float = lf.anchor_velocity.x
	l_target.x -= 104.0 / 60.0
	lf.step(DT, l_target, 1.0)
	var velocity_after: float = lf.anchor_velocity.x
	_check(velocity_after < velocity_before and velocity_after > 0.0, "reversal eases look-ahead velocity across zero, not a snap")
	_check(absf(velocity_before - velocity_after) < velocity_before * 0.5, "one frame of reversal eases the lead only partway")
	for _i in range(90):
		l_target.x -= 104.0 / 60.0
		lf.step(DT, l_target, 1.0)
	_check(lf.focus.x < l_target.x, "camera leads in the reversed direction after easing")
	_run_to_rest(lf, l_target, 1.0, 2.0)
	_check(absf(lf.focus.x - l_target.x) < 0.1, "standing still removes the look-ahead offset (%.4f)" % absf(lf.focus.x - l_target.x))

	# ---- snap_resets_history_and_far_jumps_hard_cut
	var sf = FS.new(Vector2.ZERO, 1.0)
	var s_target := Vector2.ZERO
	for _i in range(60):
		s_target.x += 1.0
		sf.step(DT, s_target, 1.0)
	var teleport_target := Vector2(-800, 420)
	sf.snap(teleport_target, 1.0)
	_check(sf.focus == FS.rest_focus(teleport_target, 1.0), "explicit snap = instant rest focus")
	var snapped_focus: Vector2 = sf.focus
	for _i in range(30):
		sf.step(DT, teleport_target, 1.0)
	_check(sf.focus == snapped_focus, "no drift after an explicit snap")
	var far := Vector2(900, -900)
	sf.step(DT, far, 1.0)
	_check(sf.focus == FS.rest_focus(far, 1.0), "unannounced jump > 360 px hard-cuts to rest focus")
	sf.snap(Vector2(10, 20), 0.5)
	_check(sf.focus == Vector2(10, 20 - bias * 0.5), "zoom_scale 0.5 halves the bias at 2x zoom")

	# ---- zoom_scale_keeps_framing_proportional
	var zf = FS.new(Vector2.ZERO, 0.5)
	_check(zf.focus == Vector2(0, -bias * 0.5), "2x zoom rest focus bias = -6")
	var z_target := Vector2.ZERO
	var moved: float = 0.0
	var z_leash_ok: bool = true
	for _i in range(21):
		z_target.y += 168.0 / 21.0
		zf.step(DT, z_target, 0.5)
		if absf(z_target.y - zf.focus.y) > leash_y * 0.5 + 0.01: z_leash_ok = false
		moved = maxf(moved, absf(zf.focus.y + bias * 0.5))
	_check(z_leash_ok, "leash halves with the 2x zoom (zoom_scale 0.5)")
	_check(moved > 80.0, "camera follows the drop at 2x zoom (moved %.2f)" % moved)
	var zoomed = FS.new(Vector2.ZERO, 0.5)
	var zoomed_rest: Vector2 = zoomed.focus
	zoomed.step(DT, Vector2(0, -2.0), 0.5)
	_check(zoomed.focus == zoomed_rest, "a 2 px nudge stays inside the 4 px deadband at 2x zoom")
	var wide = FS.new(Vector2.ZERO, 2.0)
	var wide_rest: Vector2 = wide.focus
	wide.step(DT, Vector2(0, -10.0), 2.0)
	_check(wide.focus == wide_rest, "a 10 px step stays inside the 16 px deadband at 0.5x zoom")

	# ---- zoom_scaling_keeps_screen_trailing_constant_on_a_sprint_descent
	var at_1x: float = _trailing_virtual_px(1.0)
	var at_2x: float = _trailing_virtual_px(0.5)
	var at_half: float = _trailing_virtual_px(2.0)
	_check(absf(at_1x - at_2x) < 2.5, "2x trailing matches 1x on screen (1x %.2f, 2x %.2f virtual px)" % [at_1x, at_2x])
	_check(absf(at_1x - at_half) < 2.5, "0.5x trailing matches 1x on screen (1x %.2f, 0.5x %.2f virtual px)" % [at_1x, at_half])
	_check(at_2x <= leash_y + 0.1, "2x max-slope descent stays inside the screen-proportional leash (%.2f)" % at_2x)

	# ---- follow_is_frame_rate_independent_on_a_moving_climb
	var slow_d: Vector2 = _simulate_climb_drift(1.0 / 30.0)
	var medium_d: Vector2 = _simulate_climb_drift(1.0 / 60.0)
	var fast_d: Vector2 = _simulate_climb_drift(1.0 / 144.0)
	_check((slow_d - fast_d).length() < 3.0, "30 Hz vs 144 Hz drift small (%.3f)" % (slow_d - fast_d).length())
	_check((medium_d - fast_d).length() < 1.5, "60 Hz vs 144 Hz drift small (%.3f)" % (medium_d - fast_d).length())

	# ================= CameraRig (runtime.rs) =================
	var rig = WC.new(Vector2(100, 100))
	_check(rig.zoom == 1.0 and rig.smoothed_zoom == 1.0 and rig.cover_zoom == 1.0, "rig starts at 1x zoom (target/smoothed/cover)")
	_check(rig.focus() == Vector2(100, 100 - bias), "rig initial focus = rest focus (target - 12)")
	_check(rig.snapped == Vector2(100, 100 - bias), "rig initial snapped = round(focus)")
	rig.zoom_by(1.0)
	_check(rig.zoom == 1.5, "wheel up one notch → 1.5x target")
	rig.step_follow(DT, Vector2(100, 100))
	_check(rig.zoom > rig.smoothed_zoom and rig.smoothed_zoom > 1.0, "zoom tweens toward the target (smoothed %.4f)" % rig.smoothed_zoom)
	rig.zoom_by(-8.0)
	_check(rig.zoom == 0.5, "wheel down clamps at the 0.5x stop")
	for _i in range(80):
		rig.step_follow(DT, Vector2(100, 100))
	_check(absf(rig.smoothed_zoom - 0.5) < 1.0e-4, "zoom tween settles at 0.5x (smoothed %.6f)" % rig.smoothed_zoom)
	_check(absf(rig.projection_scale() - 2.0) < 1.0e-4, "projection scale = 1/zoom = 2.0 at 0.5x")
	_check(absf(rig.coverage_zoom() - 0.5) < 1.0e-4, "coverage zoom = 0.5 after settling")
	# zoom in: cover_zoom only shrinks once the tween settles
	rig.zoom_by(1.0)
	_check(rig.zoom == 1.0, "wheel up one notch from 0.5x → 1.0x")
	rig.step_follow(DT, Vector2(100, 100))
	_check(absf(rig.coverage_zoom() - 0.5) < 1.0e-4, "cover_zoom stays wide while the zoom-in tween runs")
	for _i in range(80):
		rig.step_follow(DT, Vector2(100, 100))
	_check(absf(rig.smoothed_zoom - 1.0) < 1.0e-4, "zoom-in settles at 1.0x")
	_check(absf(rig.coverage_zoom() - 1.0) < 1.0e-4, "cover_zoom shrinks to 1.0 once settled")
	# zoom out: cover_zoom follows at once
	rig.zoom_by(-1.0)
	_check(rig.zoom == 0.5, "zoom target drops to 0.5x")
	rig.step_follow(DT, Vector2(100, 100))
	_check(absf(rig.coverage_zoom() - 0.5) < 1.0e-6, "cover_zoom grows at once on the next step for a zoom-out (%.3f)" % rig.coverage_zoom())
	rig.zoom_by(20.0)
	_check(rig.zoom == 2.0, "wheel up past the limit clamps at 2.0x")
	rig.reset_zoom()
	_check(rig.zoom == 1.0, "reset_zoom (middle mouse) returns to 1.0x")
	for _i in range(90):
		rig.step_follow(DT, Vector2(100, 100))
	_check(absf(rig.smoothed_zoom - 1.0) < 1.0e-4 and absf(rig.projection_scale() - 1.0) < 1.0e-4, "reset zoom settles at projection scale 1.0")
	# fractional notches accumulate until one whole stop
	var rig2 = WC.new(Vector2.ZERO)
	rig2.zoom_by(0.4)
	_check(rig2.zoom == 1.0, "0.4 notch accumulates, no stop change")
	rig2.zoom_by(0.4)
	_check(rig2.zoom == 1.0, "0.8 notch accumulates, no stop change")
	rig2.zoom_by(0.4)
	_check(rig2.zoom == 1.5, "1.2 notches → one stop (1.5x), 0.2 carried")
	_check(absf(rig2.wheel_accum - 0.2) < 1.0e-6, "fractional remainder carried (0.2)")
	# at a limit the accumulator is dropped so reversing responds at once
	var rig3 = WC.new(Vector2.ZERO)
	rig3.zoom_by(-5.0)
	_check(rig3.zoom == 0.5 and rig3.wheel_accum == 0.0, "clamp at the 0.5x limit drops leftover scroll")
	rig3.zoom_by(1.0)
	_check(rig3.zoom == 1.0, "reversing from the limit responds at once")
	# snapped = round(focus) every frame; look-ahead bounded
	var rig4 = WC.new(Vector2(100, 100))
	var t4 := Vector2(100, 100)
	var snap_ok: bool = true
	for _i in range(120):
		t4.x += 68.0 / 60.0
		rig4.step_follow(DT, t4)
		if rig4.snapped != Vector2(round(rig4.focus().x), round(rig4.focus().y)): snap_ok = false
	_check(snap_ok, "snapped = round(focus) every frame (whole virtual pixels)")
	_check(rig4.focus().x - t4.x <= FS.LOOK_AHEAD_MAX_X + 0.01, "walk look-ahead stays within 24 px (%.2f)" % (rig4.focus().x - t4.x))
	_check(absf(t4.x - rig4.focus().x) < 96.0 + 0.01, "player stays within the horizontal leash")

	# view_half_extents (runtime.rs view_half_extents)
	var he1: Vector2 = WC.view_half_extents(1.0)
	_check(_approx(he1.x, 240.0) and _approx(he1.y, 135.0), "view_half_extents 1x, 16:9 = (240, 135)")
	var he_half: Vector2 = WC.view_half_extents(0.5)
	_check(_approx(he_half.x, 480.0) and _approx(he_half.y, 270.0), "view_half_extents 0.5x = (480, 270) — 960x540 world region")
	var he2: Vector2 = WC.view_half_extents(2.0)
	_check(_approx(he2.x, 120.0) and _approx(he2.y, 67.5), "view_half_extents 2x = (120, 67.5) — 240x135 world region")
	var he_sq: Vector2 = WC.view_half_extents(1.0, 1.0)
	_check(_approx(he_sq.x, 135.0) and _approx(he_sq.y, 135.0), "view_half_extents square aspect = (135, 135)")
	var he_bad: Vector2 = WC.view_half_extents(1.0, -3.0)
	_check(_approx(he_bad.x, 240.0) and _approx(he_bad.y, 135.0), "invalid aspect falls back to 480/270")
	var he_clamp: Vector2 = WC.view_half_extents(9.0)
	_check(_approx(he_clamp.x, 120.0) and _approx(he_clamp.y, 67.5), "zoom clamps to ZOOM_MAX (2x)")

	# apply_to convention + world<->view mapping
	var root := Node2D.new()
	var rig5 = WC.new(Vector2(100, 100))
	rig5.apply_to(root)
	_check(root.scale == Vector2(1, 1) and root.position == Vector2(140, 47), "apply_to 1x: scale 1, position = (240,135) - snapped(100,88) = (140,47)")
	_check(rig5.world_to_view(Vector2(100, 88)) == Vector2(240, 135), "the snapped point maps to the view centre (240,135)")
	_check(rig5.world_to_view(Vector2(110, 88)) == Vector2(250, 135), "world +10 px → view +10 px at 1x")
	_check(rig5.view_to_world(Vector2(250, 135)) == Vector2(110, 88), "view_to_world inverts world_to_view")
	var mapped: Vector2 = root.position + Vector2(110, 88) * root.scale
	_check(mapped == Vector2(250, 135), "world root transform reproduces world_to_view (root.position + p*root.scale)")
	root.free()
	var rig6 = WC.new(Vector2(10, 20))
	rig6.zoom = 2.0
	rig6.smoothed_zoom = 2.0
	rig6.cover_zoom = 2.0
	rig6.snap_to(Vector2(50, 60))
	_check(rig6.snapped == Vector2(50, 54), "snap_to at 2x: focus = (50,60) - (0, 6); snapped = (50,54)")
	_check(rig6.world_to_view(Vector2(60, 54)) == Vector2(260, 135), "at 2x, world +10 px → view +20 px")
	_check(rig6.view_to_world(Vector2(260, 135)) == Vector2(60, 54), "view_to_world inverts at 2x")
	var rig7 = WC.new(Vector2(0, 0))
	rig7.zoom = 0.5
	rig7.smoothed_zoom = 0.5
	rig7.snap_to(Vector2(200, 100))
	_check(rig7.snapped == Vector2(200, 76), "snap_to at 0.5x zoom: zoom_scale 2 → bias 24 → snapped (200, 76)")
	_check(rig7.world_to_view(Vector2(220, 76)) == Vector2(250, 135), "at 0.5x zoom, world +20 px → view +10 px")
	_check(rig7.zoom_scale() == 2.0 and rig7.projection_scale() == 2.0, "at 0.5x zoom: zoom_scale 2.0 (framing doubles), projection_scale 2.0 (wider view)")
	# zoom_scale / projection_scale clamp
	_check(_approx(rig.zoom_scale(), 1.0), "zoom_scale (1/smoothed_zoom) = 1.0 at 1x")

	# ================= player -> camera integration =================
	var core := _flat_core()
	var p = _new_player(Vector2(100, 100), core)
	var cam = WC.new(p.camera_target(core))
	for _i in range(60):
		p.step(DT, {}, core)
		cam.step_follow(DT, p.camera_target(core))
	var rest_off: float = p.camera_target(core).y - cam.focus().y
	_check(absf(rest_off - bias) < 1e-6, "at rest the camera sits exactly CAMERA_Y_BIAS (12 px) above the projected feet (got %.4f)" % rest_off)
	# walk right 2 s: focus leads, snapped integer, player within leash, sprites snapped to camera
	var walk_ok: bool = true
	var lead_seen: bool = false
	for _i in range(120):
		p.step(DT, {"right": true}, core)
		cam.step_follow(DT, p.camera_target(core))
		p.camera_snapped = cam.snapped
		p.sync_visuals()
		if cam.snapped != Vector2(round(cam.focus().x), round(cam.focus().y)): walk_ok = false
		if p.camera_target(core).x - cam.focus().x < -24.0 - 8.0: walk_ok = false
		if cam.focus().x > p.pos.x: lead_seen = true
	_check(walk_ok, "walking: snapped integer, look-ahead bounded, forward lead within 24 px + spring lag")
	_check(lead_seen, "camera leads the walking direction")
	var pfo: Dictionary = p.frame_out()
	_check(pfo["camera_snapped"] == cam.snapped, "frame_out exposes camera_snapped")
	var cam_x: Vector2 = cam.snapped
	_check(pfo["screen_feet"] == Vector2(cam_x.x + round(p.ground_pose().x - cam_x.x), cam_x.y + round(p.ground_pose().y - cam_x.y)), "sprite feet snap relative to the camera")
	_check(p.position == pfo["screen_feet"], "node position follows the snapped camera-relative feet")
	_check(p.position.x + p.body.position.x == float(pfo["screen_feet"].x) - 10.0, "body absolute x = snapped feet - 10")
	# hop: camera target ignores the cosmetic lift
	p.step(DT, {"right": true, "jump": true}, core)
	var z_seen_high: bool = false
	var cam_unmoved_by_hop: bool = true
	for _i in range(50):
		var before_target: Vector2 = p.camera_target(core)
		p.step(DT, {"right": true}, core)
		cam.step_follow(DT, p.camera_target(core))
		if p.jump_z > 8.0:
			z_seen_high = true
			var gp: Vector3 = p.ground_pose()
			if absf(before_target.y - (gp.y - float(p._height(core, gp.x, gp.y)))) > 6.0: cam_unmoved_by_hop = false
	_check(z_seen_high and cam_unmoved_by_hop, "camera target ignores the hop lift (follows the ground path only)")
	_steps(p, core, {"right": true}, 10)
	# teleport: snap_to cuts the follow history
	var tp_target: Vector2 = p.camera_target(core) + Vector2(500, -300)
	cam.snap_to(tp_target)
	_check(cam.focus() == WC.rest_focus(tp_target, cam.zoom_scale()), "snap_to cuts the follow state to rest focus")
	_check(cam.snapped == Vector2(round(cam.focus().x), round(cam.focus().y)), "snap_to snaps the focus to whole pixels")

	# cliff drop through player + camera: target follows ground_pose (from -> landing), stays leashed
	var cliff := _cliff_core()
	var cp = _new_player(Vector2(50, 100), cliff)
	var ccam = WC.new(cp.camera_target(cliff))
	var fall_started: bool = false
	var fall_leash_ok: bool = true
	var fall_target_moved: bool = false
	var fall_guard: int = 0
	var t_y0: float = cp.camera_target(cliff).y
	while fall_guard < 400:
		fall_guard += 1
		var inp := {"right": true}
		cp.step(DT, inp, cliff)
		var tg: Vector2 = cp.camera_target(cliff)
		ccam.step_follow(DT, tg)
		if not cp.fall.is_empty():
			fall_started = true
			if absf(tg.y - ccam.focus().y) > leash_y + 0.01:
				# leash is checked against the target after the step; the step clamps to it
				fall_leash_ok = false
		if fall_started and cp.fall.is_empty():
			break
		if fall_started and absf(tg.y - t_y0) > 3.0:
			fall_target_moved = true
	_check(fall_started, "integration: cliff fall started while walking right")
	_check(fall_leash_ok, "integration: camera stays within the vertical leash through the fall")
	_check(fall_target_moved, "integration: camera target follows the interpolated fall path")
	for _i in range(90):
		cp.step(DT, {}, cliff)
		ccam.step_follow(DT, cp.camera_target(cliff))
	var c_off: float = cp.camera_target(cliff).y - ccam.focus().y
	_check(c_off >= bias - deadband - 0.05 and c_off <= bias + deadband + 0.05, "integration: after the fall the camera rests in the bias band (offset %.2f)" % c_off)
	cp.free()
	p.free()


# ======================================================================================
# [10] Optional: the real WorldCore extension (skipped when it is not built/loaded)
# ======================================================================================
func _test_real_world_core() -> void:
	print("[10] real WorldCore extension smoke (optional; skipped when WorldCore is not loaded)")
	if not ClassDB.class_exists("WorldCore"):
		_check(true, "WorldCore class not loaded (extension not built here): real-core smoke skipped")
		return
	var core = ClassDB.instantiate("WorldCore")
	if core == null:
		_check(true, "WorldCore could not be instantiated: real-core smoke skipped")
		return
	_check(core.has_method("height_at") and core.has_method("water_depth_at") and core.has_method("biome_at")
		and core.has_method("is_cliff_at") and core.has_method("move_explorer"),
		"WorldCore exposes height_at / water_depth_at / biome_at / is_cliff_at / move_explorer")
	_check(core.has_method("gradient_at") and core.has_method("water_flow_at") and core.has_method("solid_blocked"),
		"WorldCore exposes the optional gradient_at / water_flow_at / solid_blocked hooks")
	core.start(7)
	var spawn_arr = core.find_spawn()
	var spawn := Vector2(float(spawn_arr[0]), float(spawn_arr[1]))
	_check(spawn.length() > 1.0 and is_finite(spawn.x) and is_finite(spawn.y), "seed 7 find_spawn -> (%.2f, %.2f)" % [spawn.x, spawn.y])
	var z0: float = float(core.height_at(spawn.x, spawn.y))
	_check(is_finite(z0), "height_at(spawn) = %.3f" % z0)
	_check(int(core.biome_at(spawn.x, spawn.y)) >= 0 and int(core.biome_at(spawn.x, spawn.y)) <= 8, "biome_at(spawn) in 0..8")

	# gradient_at agrees with the HeightField::gradient_at formula (central differences, e = 0.25)
	var g: Vector2 = core.gradient_at(spawn.x, spawn.y)
	var e: float = 0.25
	var gx: float = (float(core.height_at(spawn.x + e, spawn.y)) - float(core.height_at(spawn.x - e, spawn.y))) / (2.0 * e)
	var gy: float = (float(core.height_at(spawn.x, spawn.y + e)) - float(core.height_at(spawn.x, spawn.y - e))) / (2.0 * e)
	_check(absf(g.x - gx) < 1e-3 and absf(g.y - gy) < 1e-3, "gradient_at = central differences e=0.25 (%.4f, %.4f vs %.4f, %.4f)" % [g.x, g.y, gx, gy])

	# direct move_explorer query shapes (crate advance_explorer semantics, opts accepted)
	var raw: Dictionary = core.move_explorer(spawn.x, spawn.y, 0.0, 0.0, {"allow_fall": true})
	_check(raw.has("x") and raw.has("y") and raw.has("drop"), "move_explorer returns {x, y, drop, ...}")
	var n0: Dictionary = WP.normalize_outcome(raw, spawn)
	_check(n0["drop"] == null and (n0["pos"] - spawn).length() < 1e-4, "normalize_outcome: zero-delta query stays at spawn")
	var raw2 = core.move_explorer(spawn.x, spawn.y, 1.0, 0.0, {"allow_fall": true})
	var n2: Dictionary = WP.normalize_outcome(raw2, spawn)
	_check(n2["pos"] != spawn and is_finite(n2["pos"].x), "normalize_outcome parses a real 1 px query (moved %.3f px)" % (n2["pos"] - spawn).length())

	# a real cliff drop through WorldPlayer: locate a cliff sample with the cheap combined
	# `sample(x, y)` query, then walk into it from around the wall until move_explorer reports
	# a drop of real height; then drive the actual WorldPlayer into that cliff.
	var drop_hit: Dictionary = {}
	var found: bool = false
	var probes: int = 0
	var cliff_pt := Vector2.INF
	for jy in range(-52, 53):
		if found or cliff_pt != Vector2.INF:
			break
		for jx in range(-52, 53):
			var qx: float = spawn.x + float(jx) * 6.0
			var qy: float = spawn.y + float(jy) * 6.0
			var smp = core.sample(qx, qy)
			if smp is Dictionary and bool(smp.get("cliff", false)):
				cliff_pt = Vector2(qx, qy)
				break
	if cliff_pt != Vector2.INF:
		for d in [Vector2(1, 0), Vector2(-1, 0), Vector2(0, 1), Vector2(0, -1)]:
			if found:
				break
			for back in [2.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0]:
				for step_len in [4.0, 8.0, 14.0]:
					probes += 1
					var start_p: Vector2 = cliff_pt - d * back
					var r: Dictionary = core.move_explorer(start_p.x, start_p.y, d.x * (back + step_len), d.y * (back + step_len), {"allow_fall": true})
					var nn: Dictionary = WP.normalize_outcome(r, start_p)
					if nn["drop"] != null and (nn["drop"]["landing"] - start_p).length() > 4.0:
						drop_hit = {"from": start_p, "landing": nn["drop"]["landing"], "dir": d}
						found = true
						break
				if found:
					break
	if not found:
		print("  (no cliff drop found near a cliff sample within the probe budget; drop part skipped)")
		_check(true, "no nearby cliff drop found to exercise through WorldPlayer (informative)")
	else:
		_check(true, "found a real cliff drop near cliff sample (%.1f, %.1f): from (%.1f, %.1f) dir %s -> landing (%.1f, %.1f)" % [cliff_pt.x, cliff_pt.y, drop_hit["from"].x, drop_hit["from"].y, str(drop_hit["dir"]), drop_hit["landing"].x, drop_hit["landing"].y])
		var p = _new_player(drop_hit["from"], core)
		var inp := {"right": drop_hit["dir"].x > 0.5, "left": drop_hit["dir"].x < -0.5, "down": drop_hit["dir"].y > 0.5, "up": drop_hit["dir"].y < -0.5, "sprint": true}
		var fell: bool = false
		var gfollow: int = 0
		while gfollow < 240 and not fell:
			p.step(DT, inp, core)
			gfollow += 1
			if not p.fall.is_empty():
				fell = true
		_check(fell, "walking into the real cliff triggers a cliff fall through WorldPlayer (%d frames from the probe start)" % gfollow)
		if fell:
			var f_from: Vector2 = p.fall["from"]
			var f_landing: Vector2 = p.fall["landing"]
			var drop_px: float = maxf(0.0, float(core.height_at(f_from.x, f_from.y)) - float(core.height_at(f_landing.x, f_landing.y)))
			var exp_fall: Dictionary = WP.fall_params(drop_px)
			_check(_approx(float(p.fall["duration"]), float(exp_fall["duration"]), 1e-5), "real fall duration matches fall_params(drop_px %.1f) = %.3f s" % [drop_px, float(p.fall["duration"])])
			_check(_approx(float(p.fall["arc_h"]), float(exp_fall["arc_h"]), 1e-5), "real fall arc_h matches fall_params (%.2f px)" % float(p.fall["arc_h"]))
			_check(drop_px > 1.0, "real drop has a positive height (%.2f px)" % drop_px)
			var land_ev: Variant = null
			var g6: int = 0
			while not p.fall.is_empty() and g6 < 200:
				p.step(DT, {}, core)
				g6 += 1
				if p.last_events["landed"] != null:
					land_ev = p.last_events["landed"]
			_check(p.fall.is_empty() and p.pos == f_landing, "real fall lands at the core's landing point")
			_check(land_ev != null and bool(land_ev["heavy"]), "real cliff landing is heavy")
			if land_ev != null:
				_check(_approx(float(land_ev["impact"]), clampf(0.62 + drop_px / 30.0, 0.62, 1.0), 1e-5), "real heavy impact = clamp(0.62 + drop_px/30) = %.3f" % float(land_ev["impact"]))
		# free the player used by this optional section
		if _owned_players.has(p):
			_owned_players.erase(p)
		p.free()

	# real water: find a deep (swim) point and a flowing point with the cheap queries, then
	# check the posture thresholds, crop rows and the drift hook against the live core.
	var swim_pt := Vector2.INF
	var flow_pt := Vector2.INF
	var flow_vec := Vector3.ZERO
	var water_probes: int = 0
	for jy in range(-70, 71):
		if swim_pt != Vector2.INF and flow_pt != Vector2.INF:
			break
		for jx in range(-70, 71):
			var wx: float = spawn.x + float(jx) * 10.0
			var wy: float = spawn.y + float(jy) * 10.0
			water_probes += 1
			var wd: float = float(core.water_depth_at(wx, wy))
			if swim_pt == Vector2.INF and wd > 0.5:
				swim_pt = Vector2(wx, wy)
			if flow_pt == Vector2.INF and wd > 0.05:
				var fv = core.water_flow_at(wx, wy)
				if fv is Vector3 and fv.z > 0.12:
					flow_pt = Vector2(wx, wy)
					flow_vec = fv
			if swim_pt != Vector2.INF and flow_pt != Vector2.INF:
				break
	if swim_pt != Vector2.INF:
		var dp = _new_player(swim_pt, core)
		var df: Dictionary = dp.step(DT, {}, core)
		var d_depth: float = clampf(float(core.water_depth_at(swim_pt.x, swim_pt.y)), 0.0, 1.0)
		_check(dp.posture == WP.posture_from_depth(d_depth) and dp.posture == WP.SWIM, "real deep water (depth %.2f): posture Swim (%.1f, %.1f)" % [d_depth, swim_pt.x, swim_pt.y])
		_check(dp.swimming and not dp.wading and int(df["wade_rows"]) == 11, "real deep water: swimming, 11-row float crop")
		_check(df["clip"] == WP.CLIP_SWIM_IDLE, "real deep water: idle treading plays SwimIdle")
		var exp_tint: Color = WP.depth_water_tint(d_depth)
		_check(df["tint"] == Color(exp_tint.r, exp_tint.g, exp_tint.b, 150.0 / 255.0), "real deep water: submerged tint = depth band colour %.2f at alpha 150 (got %s)" % [d_depth, str(df["tint"])])
		_steps(dp, core, {"right": true}, 20)
		_check(is_finite(dp.pos.x) and is_finite(dp.water_depth), "real deep water: swimming holds for 20 frames without errors")
	else:
		print("  (no deep-water point found within the scan; swim part skipped)")
		_check(true, "no deep-water point found within the scan (informative)")
	if flow_pt != Vector2.INF:
		var fp = _new_player(flow_pt, core)
		var fdepth: float = clampf(float(core.water_depth_at(flow_pt.x, flow_pt.y)), 0.0, 1.0)
		fp.step(DT, {}, core)
		var fpos0: Vector2 = fp.pos
		var flow_dir := Vector2(flow_vec.x, flow_vec.y).normalized()
		_steps(fp, core, {}, 8)
		var disp: Vector2 = fp.pos - fpos0
		var exp_factor: float = WP.current_factor(WP.posture_from_depth(fdepth), fdepth)
		_check(disp.length() > 0.05, "real flowing water (flow speed %.2f, depth %.2f): current drifts the idle explorer %.2f px in 8 frames" % [flow_vec.z, fdepth, disp.length()])
		_check(disp.normalized().dot(flow_dir) > 0.3, "real current drift follows the local flow direction (dot %.2f)" % disp.normalized().dot(flow_dir))
		_check(exp_factor > 0.0 and fp.locomotion.speed() == 0.0, "real current drift never accumulates in the locomotion velocity (posture factor %.2f)" % exp_factor)
		if _owned_players.has(fp):
			_owned_players.erase(fp)
		fp.free()
	else:
		print("  (no flowing-water point found within the scan; drift part skipped)")
		_check(true, "no flowing-water point found within the scan (informative)")

	# real solid_blocked hook: register a tile collider in front of the spawn, walk into it,
	# and check the explorer stops pressed against the footprint; then clear the registry.
	var walk_pt: Vector2 = spawn
	var unblocked_core_x: float = 0.0
	var c2 = ClassDB.instantiate("WorldCore")
	c2.start(7)
	var p_free = _new_player(walk_pt, c2)
	_steps(p_free, c2, {"right": true}, 60)
	unblocked_core_x = p_free.pos.x - walk_pt.x
	_owned_players.erase(p_free)
	p_free.free()
	c2 = null
	core.clear_colliders()
	var col_x: float = walk_pt.x + 45.0
	var col_y: float = walk_pt.y
	var collider_entries: Array = [[col_x, col_y, 20.0, 30.0]]
	core.set_tile_colliders(0, 0, collider_entries)
	_check(int(core.collider_count()) == 1, "WorldCore collider registry accepts a tile collider (count %d)" % int(core.collider_count()))
	_check(bool(core.solid_blocked(col_x - 26.5, col_y, col_x - 23.5, col_y)), "solid_blocked refuses a step entering the expanded footprint")
	_check(not bool(core.solid_blocked(col_x - 30.0, col_y, col_x - 27.0, col_y)), "solid_blocked allows a step outside the expanded footprint")
	var cp2 = _new_player(walk_pt, core)
	_steps(cp2, core, {"right": true}, 60)
	var blocked_dx: float = cp2.pos.x - walk_pt.x
	_check(blocked_dx < unblocked_core_x - 5.0, "a registered footprint blocks the explorer (walked %.1f px vs %.1f px free)" % [blocked_dx, unblocked_core_x])
	_check(blocked_dx < 24.0, "the explorer stops in front of the registered ellipse (dx %.1f < 20+4.5)" % blocked_dx)
	_check(bool(core.solid_blocked(cp2.pos.x, cp2.pos.y, cp2.pos.x + 1.0, cp2.pos.y)), "the stopped explorer is pressed against the footprint (next step refused)")
	_check(not bool(core.solid_blocked(cp2.pos.x, cp2.pos.y, cp2.pos.x - 1.0, cp2.pos.y)), "moving away from the footprint is allowed")
	_owned_players.erase(cp2)
	cp2.free()
	core.clear_colliders()
	_check(int(core.collider_count()) == 0, "clear_colliders empties the registry")

	# walk on the real world from the spawn: projection/snapping/water bookkeeping stay consistent
	var wp = _new_player(spawn, core)
	var cam = WC.new(wp.camera_target(core))
	var ok_finite: bool = true
	var ok_proj: bool = true
	var ok_snap: bool = true
	var ok_water: bool = true
	var ok_cam: bool = true
	var start_pos: Vector2 = wp.pos
	for i in range(150):
		wp.step(DT, {"right": true, "sprint": i >= 60}, core)
		cam.step_follow(DT, wp.camera_target(core))
		wp.camera_snapped = cam.snapped
		wp.sync_visuals()
		if not (is_finite(wp.pos.x) and is_finite(wp.pos.y) and is_finite(wp.water_depth) and is_finite(cam.focus().x) and is_finite(cam.focus().y)):
			ok_finite = false
		var gz: float = float(core.height_at(wp.pos.x, wp.pos.y))
		var fo: Dictionary = wp.frame_out()
		var exp_y: float = float(wp.pos.y) - gz
		if wp.fall.is_empty() and wp.jump_z == 0.0:
			if absf(float(fo["ground_feet"].y) - (cam.snapped.y + round(exp_y - cam.snapped.y))) > 1e-6:
				ok_proj = false
		if wp.camera_snapped != cam.snapped:
			ok_snap = false
		if wp.fall.is_empty() and wp.jump_z <= 0.0 and wp.jump_vel <= 0.0:
			var cdp: float = clampf(float(core.water_depth_at(wp.pos.x, wp.pos.y)), 0.0, 1.0)
			if absf(wp.water_depth - cdp) > 1e-5 or wp.posture != WP.posture_from_depth(cdp):
				ok_water = false
		if absf(exp_y - cam.focus().y) > WC.FollowState.LEASH_Y + 0.01 and wp.fall.is_empty():
			ok_cam = false
	_check(ok_finite, "real world: 150 frames of walking/sprinting stay finite")
	_check((wp.pos - start_pos).length() > 20.0, "real world: explorer walked on real terrain (%.1f px)" % (wp.pos - start_pos).length())
	_check(ok_proj, "real world: frame_out ground row = cam + round((y - height_at) - cam) every grounded frame")
	_check(ok_snap, "real world: camera snapped is applied to the player sprites")
	_check(ok_water, "real world: water_depth/posture track the core's water_depth_at each grounded frame")
	_check(ok_cam, "real world: vertical camera leash holds on real terrain (except during falls)")
	_check(wp.clip() in [WP.CLIP_IDLE, WP.CLIP_IDLE_BLINK, WP.CLIP_IDLE_LOOK, WP.CLIP_WALK, WP.CLIP_RUN, WP.CLIP_TURN, WP.CLIP_JUMP_TAKEOFF, WP.CLIP_JUMP_RISE, WP.CLIP_JUMP_APEX, WP.CLIP_JUMP_FALL, WP.CLIP_LAND, WP.CLIP_SWIM_IDLE, WP.CLIP_SWIM], "real world: clip index in range")
	print("  (real-core smoke: %d drop probes, final pos (%.2f, %.2f), posture %s, depth %.3f)" % [probes, wp.pos.x, wp.pos.y, WP.posture_name(wp.posture), wp.water_depth])
	core = null
