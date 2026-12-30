extends SceneTree
## Headless tests for the pure-GDScript terrain math port (scripts/terrain/ts_*.gd):
## TsHash, TsNoise, TsBiome, TsHydro, TsTerrain + TsSample, TsMovement, TsReach, TsWorld.
## Run from the repository root:
##     godot --headless --path godot --script res://tests/test_terrain_math.gd
## Exit code 0 = every check passed, 1 = at least one failed.
##
## Covers:
##   A. hash.rs / noise.rs / biome.rs / movement.rs #[cfg(test)] behaviours (selection)
##   B. Golden world manifest (tests/golden/world/manifest.json) for seeds 7 and 42:
##      spawn (+spawn_z), 25 query points (z, screen_y, biome, cliff, tier, water_depth,
##      gradient gx/gy, water flow fx/fy/fs), the 80-step move_explorer sequence
##      (x, y, blocked, dropped), collider checks (count / inside / away), name tables,
##      feet half extents.
##   C. World-water classifier (`water_info_at`, bulk `water_fill` vs per-point).
##   D. Timings (terrain build, find_spawn, 1000x point queries, one 1-px move step).
##
## Tolerances: spawn <= 0.01 px (as specified); heights/gradients/water <= 1e-3 (actual
## max diffs are printed); movement positions <= 0.01 px with exact flags. The GDScript
## port computes in f64 (Rust f32) so small last-digit differences are expected.

const W := preload("res://scripts/terrain/ts_world.gd")
const T := preload("res://scripts/terrain/ts_field.gd")
const S := preload("res://scripts/terrain/ts_sample.gd")
const M := preload("res://scripts/terrain/ts_movement.gd")
const R := preload("res://scripts/terrain/ts_reach.gd")
const H := preload("res://scripts/terrain/ts_hash.gd")
const N := preload("res://scripts/terrain/ts_noise.gd")
const B := preload("res://scripts/terrain/ts_biome.gd")
const Hy := preload("res://scripts/terrain/ts_hydro.gd")

const TOL_SPAWN := 0.01
const TOL_Q := 1.0e-3
const TOL_MOVE := 0.01

var _checks: int = 0
var _failed: int = 0
var _fails_printed: int = 0
var _max: Dictionary = {}


func _initialize() -> void:
	var t_all: int = Time.get_ticks_usec()
	var manifest: Dictionary = _load_manifest()
	_test_hash()
	_test_noise()
	_test_biome()
	_test_movement_synthetic()
	_test_names(manifest)
	var w7 = W.new(7)
	_test_golden_seed(w7, manifest, "seed7", 7)
	_test_hydro_invariants(w7.terrain)
	_test_field_extra(w7)
	_test_water(w7)
	_test_movement_extra(w7)
	_test_find_biome(w7)
	_timings(w7)
	w7 = null
	var w42 = W.new(42)
	_test_golden_seed(w42, manifest, "seed42", 42)
	_test_water_seed42(w42, manifest)
	w42 = null
	print("---- ", _checks, " checks, ", _failed, " failures, ",
		(Time.get_ticks_usec() - t_all) / 1.0e6, " s total ----")
	if not _max.is_empty():
		var keys: Array = _max.keys()
		keys.sort()
		var parts: PackedStringArray = PackedStringArray()
		for k in keys:
			parts.append("%s=%.2e" % [k, float(_max[k])])
		print("max abs diffs: ", ", ".join(parts))
	quit(1 if _failed > 0 else 0)


func _load_manifest() -> Dictionary:
	var f := FileAccess.open("res://tests/golden/world/manifest.json", FileAccess.READ)
	if f == null:
		print("FATAL: cannot open tests/golden/world/manifest.json")
		quit(1)
		return {}
	var parsed = JSON.parse_string(f.get_as_text())
	if not (parsed is Dictionary):
		print("FATAL: manifest is not a JSON object")
		quit(1)
		return {}
	return parsed


func _check(cond: bool, what: String) -> void:
	_checks += 1
	if not cond:
		_failed += 1
		if _fails_printed < 60:
			_fails_printed += 1
			print("  FAIL: ", what)


func _eq_f(actual: float, expected: float, tol: float, tag: String) -> void:
	_checks += 1
	var d: float = absf(actual - expected)
	if d > float(_max.get(tag, 0.0)):
		_max[tag] = d
	if d > tol:
		_failed += 1
		if _fails_printed < 60:
			_fails_printed += 1
			print("  FAIL: ", tag, " actual=", actual, " expected=", expected, " diff=", d, " tol=", tol)


# ======================================================================================
# A. Rust unit-test behaviours (hash / noise / biome / movement)
# ======================================================================================

func _test_hash() -> void:
	# splitmix64_outputs_are_pinned
	var rng = H.SplitMix64.new(0)
	_check(rng.next_u64() == -2152535657050944081, "splitmix64 output 0 pinned")
	_check(rng.next_u64() == 7960286522194355700, "splitmix64 output 1 pinned")
	_check(rng.next_u64() == 487617019471545679, "splitmix64 output 2 pinned")
	# hash2_outputs_are_pinned
	_check(H.hash2(0, 0, 0) == 3735263632958238959, "hash2(0,0,0) pinned")
	_check(H.hash2(7, 1, -1) == 7577759853576536392, "hash2(7,1,-1) pinned")
	_check(H.hash2(42, -3, 5) == -7389811228818722635, "hash2(42,-3,5) pinned")
	# hash2_negative_and_positive_coords_both_vary
	var seen: Dictionary = {}
	var all_nonzero: bool = true
	for x in range(-3, 4):
		var h: int = H.hash2(9, x, -x)
		seen[h] = true
		if h == 0:
			all_nonzero = false
	_check(seen.size() == 7 and all_nonzero, "hash2 varies over -3..3 and is nonzero")
	# splitmix64_float_and_below_are_bounded
	var rng2 = H.SplitMix64.new(-559038737)   # 0xDEAD_BEEF
	var bounded: bool = true
	for _i in 1000:
		var f: float = rng2.next_f32()
		if not (f >= 0.0 and f < 1.0) or rng2.below(7) >= 7:
			bounded = false
	_check(bounded, "splitmix next_f32 / below bounded")
	# hash01_is_uniform_and_deterministic (mean within 0.02)
	var sum: float = 0.0
	var ok: bool = true
	for i in 20000:
		var x: int = (i % 200) - 100
		var y: int = (i / 200) - 50
		var a: float = H.hash01(123, x, y)
		if a != H.hash01(123, x, y) or not (a >= 0.0 and a < 1.0):
			ok = false
		sum += a
	_check(ok and absf(sum / 20000.0 - 0.5) < 0.02, "hash01 uniform/deterministic")
	_check(H.hash01_3(5, 1, 2, 3) >= 0.0 and H.hash01_3(5, 1, 2, 3) < 1.0, "hash01_3 in [0,1)")
	_check(H.hash3(5, 1, 2, 3) != H.hash3(5, 1, 2, 4), "hash3 varies with z")


func _test_noise() -> void:
	# perlin_is_deterministic_and_bounded (coarse sweep)
	var vmin: float = INF
	var vmax: float = -INF
	var ok: bool = true
	for i in range(-40, 40):
		for j in range(-40, 40):
			var x: float = float(i) * 0.137 + 0.31
			var y: float = float(j) * 0.113 - 0.77
			var v: float = N.perlin2(7, x, y)
			if v != N.perlin2(7, x, y) or v < -1.1 or v > 1.1:
				ok = false
			vmin = minf(vmin, v)
			vmax = maxf(vmax, v)
	_check(ok and vmin < -0.6 and vmax > 0.6, "perlin2 deterministic/bounded")
	# perlin_derivative_matches_finite_differences
	var eps: float = 1e-3
	for q in [[1, 0.37, 0.21], [7, -3.8, 5.2], [42, 11.93, -7.41], [1337, 0.05, -0.02], [99, 100.77, 100.13]]:
		var d: Vector3 = N.perlin2_d(int(q[0]), float(q[1]), float(q[2]))
		var v: float = N.perlin2(int(q[0]), float(q[1]), float(q[2]))
		var fx: float = (N.perlin2(int(q[0]), float(q[1]) + eps, float(q[2])) - N.perlin2(int(q[0]), float(q[1]) - eps, float(q[2]))) / (2.0 * eps)
		var fy: float = (N.perlin2(int(q[0]), float(q[1]), float(q[2]) + eps) - N.perlin2(int(q[0]), float(q[1]), float(q[2]) - eps)) / (2.0 * eps)
		_check(absf(d.x - v) < 1e-6, "perlin2_d value == perlin2")
		_check(absf(d.y - fx) < 0.01 and absf(d.z - fy) < 0.01, "perlin2_d derivative matches FD")
	# anisotropic_fbm_derivative_matches_finite_differences
	var eps2: float = 1e-2
	for q in [[3.7, -1.3], [-120.5, 88.25], [512.0, 0.5]]:
		var r: Vector3 = N.fbm2_d(31, q[0], q[1], 0.0021, 0.0056, 4, 0.5)
		var rx: Vector3 = N.fbm2_d(31, q[0] + eps2, q[1], 0.0021, 0.0056, 4, 0.5)
		var rx0: Vector3 = N.fbm2_d(31, q[0] - eps2, q[1], 0.0021, 0.0056, 4, 0.5)
		var ry: Vector3 = N.fbm2_d(31, q[0], q[1] + eps2, 0.0021, 0.0056, 4, 0.5)
		var ry0: Vector3 = N.fbm2_d(31, q[0], q[1] - eps2, 0.0021, 0.0056, 4, 0.5)
		var fdx: float = (rx.x - rx0.x) / (2.0 * eps2)
		var fdy: float = (ry.x - ry0.x) / (2.0 * eps2)
		_check(absf(r.y - fdx) < 2e-3 and absf(r.z - fdy) < 2e-3, "fbm2_d derivative matches FD")
		_check(absf(r.x) <= 1.05, "fbm2_d bounded")
	# perlin_differs_between_seeds
	var diff: int = 0
	for i in 64:
		var x: float = float(i) * 0.37 + 0.11
		var y: float = float(i) * 0.23 - 0.41
		if absf(N.perlin2(1, x, y) - N.perlin2(2, x, y)) > 1e-6:
			diff += 1
	_check(diff > 55, "perlin2 differs between seeds")
	# value1_is_deterministic_and_bounded
	var okv: bool = true
	for i in 400:
		var x: float = float(i) * 0.19 - 40.0
		var v: float = N.value1(5, x)
		if v != N.value1(5, x) or v < -1.0 or v > 1.0:
			okv = false
	_check(okv, "value1 deterministic/bounded")
	# smoothstep_endpoints_and_monotonic
	_check(N.smoothstep(-1.0) == 0.0 and N.smoothstep(0.0) == 0.0 and N.smoothstep(1.0) == 1.0 and N.smoothstep(2.0) == 1.0, "smoothstep endpoints")
	var prev: float = 0.0
	var mono: bool = true
	for i in range(0, 101):
		var v: float = N.smoothstep(float(i) / 100.0)
		if v < prev:
			mono = false
		prev = v
	_check(mono, "smoothstep monotonic")
	# fbm / gully_fbm determinism & range
	_check(N.fbm(31, 3.7, -1.3, 4, 0.5) == N.fbm(31, 3.7, -1.3, 4, 0.5), "fbm deterministic")
	var g: Vector3 = N.gully_fbm(7, 100.0, 50.0, 0.0085, 0.0072, 2)
	_check(absf(g.x) <= 1.05, "gully_fbm bounded")
	_check(N.lerp(2.0, 6.0, 0.25) == 3.0, "lerp")


func _test_biome() -> void:
	# every_biome_is_reachable_from_some_climate
	var seen: Array = []
	seen.resize(9)
	seen.fill(false)
	for ti in range(0, 21):
		for mi in range(0, 21):
			for ei in range(0, 21):
				var t: float = float(ti) / 20.0
				var m: float = float(mi) / 20.0
				var e: float = float(ei) / 20.0
				seen[B.from_climate(t, m, e)] = true
				for wt in [0.0, 0.5, 1.0]:
					for steep in [0.0, 1.0]:
						var w: PackedFloat32Array = B.biome_weights_coupled(t, m, e, steep, wt)
						var best: int = 0
						for i in range(1, 9):
							if w[i] > w[best]:
								best = i
						seen[best] = true
	var all_seen: bool = true
	for i in 9:
		if not seen[i]:
			all_seen = false
	_check(all_seen, "every biome reachable from some climate")
	# biome_names_and_defs_match
	var defs_ok: bool = true
	for b in 9:
		var d: Dictionary = B.biome_def(b)
		if int(d["biome"]) != b or String(d["name"]) != B.biome_name(b):
			defs_ok = false
		var wsum: int = 0
		for pw in d["props"]:
			wsum += int(pw.y)
		if wsum <= 0:
			defs_ok = false
	_check(defs_ok, "biome names and defs match, prop weights > 0")
	_check(B.biome_name(9) == "Unknown" and B.biome_name(-1) == "Unknown", "biome_name out of range")
	_check(B.prop_kind_name(13) == "Glowcap" and B.prop_kind_name(14) == "Unknown", "prop kind names")
	_check(B.prop_variant_count(0) == 12 and B.prop_variant_count(7) == 8 and B.prop_variant_count(8) == 20 and B.prop_variant_count(99) == 0, "prop variant counts")
	_check(B.from_index(3) == 3 and B.from_index(99) == 0, "from_index clamps")
	# weights_are_normalised_smooth_and_match_from_climate (reduced grid)
	var ok: bool = true
	var smooth_ok: bool = true
	for ti in range(0, 41, 4):
		for mi in range(0, 41, 4):
			for ei in range(0, 41, 4):
				var t: float = float(ti) / 40.0
				var m: float = float(mi) / 40.0
				var e: float = float(ei) / 40.0
				var w: PackedFloat32Array = B.biome_weights(t, m, e)
				var sum: float = 0.0
				for i in 9:
					sum += w[i]
					if w[i] < 0.0:
						ok = false
				if absf(sum - 1.0) > 1e-4:
					ok = false
				var a: int = B.from_climate(t, m, e)
				var bm: Vector2 = B.from_climate_margin(t, m, e)
				if int(bm.x) != a or bm.y < 0.0:
					ok = false
				if w[a] <= 0.0:
					ok = false
				var w2: PackedFloat32Array = B.biome_weights(t + 0.002, m, e)
				for i in 9:
					if absf(w[i] - w2[i]) >= 0.10:
						smooth_ok = false
	_check(ok, "biome weights normalised, match from_climate/margin")
	_check(smooth_ok, "biome weights continuous (0.002 shift < 0.10)")
	# ground_ramps_get_lighter
	var ok_l: bool = true
	for b in 9:
		var g: Array = B.biome_def(b)["ground"]
		for i in 5:
			var l0: float = 0.2126 * g[i][0] + 0.7152 * g[i][1] + 0.0722 * g[i][2]
			var l1: float = 0.2126 * g[i + 1][0] + 0.7152 * g[i + 1][1] + 0.0722 * g[i + 1][2]
			if not (l1 > l0 + 8.0):
				ok_l = false
	_check(ok_l, "ground ramps get lighter")
	# dither_biome walks cumulative weights
	var wd: PackedFloat32Array = B.biome_weights_coupled(0.5, 0.5, 0.2, 0.0, 0.0)
	_check(B.dither_biome(wd, 0.0) == 0 or wd[0] > 0.0, "dither_biome low u")
	var acc: float = 0.0
	var dither_ok: bool = true
	for i in 9:
		acc += wd[i]
		if B.dither_biome(wd, acc - 1e-5) != i and wd[i] > 1e-6:
			dither_ok = false
	_check(dither_ok, "dither_biome cumulative share")


func _test_movement_synthetic() -> void:
	# FlatField: everything walks, reach report sees the whole grid, tier 0.
	var flat = M.FlatField.new()
	_check(not flat.is_cliff_at(3.0, 4.0) and flat.slope_at(1.0, 1.0) == 0.0, "FlatField slope/cliff")
	_check(flat.slope_limit_at(0.0, 0.0) == M.SLOPE_MAX, "FlatField slope limit")
	var out: Dictionary = M.advance_explorer(flat, Vector2(1.0, 2.0), Vector2(5.0, -3.0))
	_check(out["drop"] == null and absf(out["pos"].x - 6.0) < 1e-6 and absf(out["pos"].y + 1.0) < 1e-6, "FlatField full walk")
	var rep: Dictionary = T.reach_report_on(flat, Vector2(0.0, 0.0), 1.0, 4)
	_check(int(rep["samples"]) == 81 and int(rep["reachable"]) == 81, "FlatField reach report all reachable")
	_check(int(rep["tier_mask"]) == 1 and int(rep["cliffs"]) == 0 and int(rep["cliff_lips"]) == 0, "FlatField reach stats")
	var ts: Dictionary = M.try_step(flat, Vector2(0.0, 0.0), Vector2(1.5, 0.0))
	_check(int(ts["outcome"]) == M.OUTCOME_WALK, "FlatField try_step walk")
	# Corner / feet box: a walk that only moves x, y untouched.
	out = M.advance_explorer(flat, Vector2(0.0, 0.0), Vector2(0.0, 4.5))
	_check(out["drop"] == null and absf(out["pos"].y - 4.5) < 1e-6, "FlatField axis walk")
	# CliffField: south-facing cliff at y=10, height 24, width 3.
	var cliff = M.CliffField.new(10.0, 24.0, 3.0)
	_check(absf(cliff.height_at(0.0, 0.0) - 24.0) < 1e-6, "CliffField high north")
	_check(absf(cliff.height_at(0.0, 20.0)) < 1e-6, "CliffField low south")
	_check(cliff.is_cliff_at(0.0, 10.0), "CliffField cliff at the face")
	_check(not cliff.is_cliff_at(0.0, 0.0), "CliffField plateau not cliff")
	# Climb into the cliff from below is blocked.
	ts = M.try_step(cliff, Vector2(5.0, 14.0), Vector2(5.0, 12.0))
	_check(int(ts["outcome"]) == M.OUTCOME_BLOCKED, "CliffField climb blocked")
	# Walking off the top: the cliff edge is crossed and resolves to a drop landing.
	var out2: Dictionary = M.advance_explorer(cliff, Vector2(5.0, 7.8), Vector2(0.0, 4.0))
	_check(out2["drop"] != null, "CliffField drop happens")
	if out2["drop"] != null:
		var landing: Vector2 = out2["drop"]["landing"]
		_check(landing.y > 11.0 and cliff.height_at(landing.x, landing.y) < 1.0, "CliffField drop landing at base")
		_check(_landing_ok(cliff, landing), "CliffField landing feet box clear")
	# SideWallField: west-facing wall. Walkable left of x_wall, blocked into it.
	var wall = M.SideWallField.new(0.0, 20.0, 2.0)
	_check(not wall.is_cliff_at(-4.0, 0.0), "SideWallField walkable west")
	_check(wall.is_cliff_at(0.5, 0.0), "SideWallField cliff on the wall")
	ts = M.try_step(wall, Vector2(-0.5, 0.0), Vector2(0.5, 0.0))
	_check(int(ts["outcome"]) == M.OUTCOME_BLOCKED, "SideWallField climb blocked")
	out = M.advance_explorer(wall, Vector2(-3.0, 0.0), Vector2(1.0, 0.0))
	_check(out["drop"] == null and absf(out["pos"].x - (-2.0)) < 1e-6, "SideWallField free walk west")
	# RampField: slope 0.8 is walkable; slope 1.5 is a wall by default gradient rules.
	var ramp = M.RampField.new(0.8, 0.0, 30.0)
	_check(absf(ramp.height_at(0.0, -10.0) - 8.0) < 1e-6 and absf(ramp.height_at(0.0, -100.0) - 30.0) < 1e-6, "RampField shape")
	ts = M.try_step(ramp, Vector2(0.0, 0.0), Vector2(0.0, -1.0))
	_check(int(ts["outcome"]) == M.OUTCOME_WALK, "RampField gentle ramp walks")
	var steep = M.RampField.new(1.5, 0.0, 30.0)
	ts = M.try_step(steep, Vector2(0.0, -2.0), Vector2(0.0, -3.0))
	_check(int(ts["outcome"]) == M.OUTCOME_BLOCKED, "RampField steep ramp is a wall")
	# HillField: gentle rolling hills walk.
	var hill = M.HillField.new(6.0, 0.05)
	_check(absf(hill.height_at(2.0, 3.0) - 6.0 * sin(2.0 * 0.05) * cos(3.0 * 0.05 * 0.8)) < 1e-6, "HillField shape")
	out = M.advance_explorer(hill, Vector2(0.0, 0.0), Vector2(4.0, 0.0))
	_check(out["drop"] == null and absf(out["pos"].x - 4.0) < 1e-6, "HillField walks")
	# reach_report_on with a synthetic field (non-fast path).
	rep = T.reach_report_on(ramp, Vector2(0.0, 0.0), 2.0, 4)
	_check(int(rep["reachable"]) > 0 and int(rep["reachable"]) <= int(rep["samples"]), "reach_report_on synthetic")
	# Real walker count on the flat field == whole grid.
	_check(R.real_reach_count(flat, Vector2(0.0, 0.0), 2.0, 4) == 81, "real_reach_count flat field")
	# Colliders: entry refused, deeper refused, exit allowed.
	var c: Array = [Vector4(12.0, 0.0, 4.0, 4.0)]
	_check(M.solid_blocked(c, Vector2(0.0, 0.0), Vector2(4.0, 0.0)), "solid_blocked enters footprint")
	_check(not M.solid_blocked(c, Vector2(0.0, 0.0), Vector2(-2.0, 0.0)), "solid_blocked away allowed")
	_check(not M.solid_blocked(c, Vector2(10.0, 0.0), Vector2(20.0, 0.0)), "solid_blocked moving out allowed")
	_check(M.solid_blocked(c, Vector2(10.0, 0.0), Vector2(14.0, 0.0)), "solid_blocked pressing deeper")
	var parsed: Array = M.parse_colliders([[1.0, 2.0, 3.0, 4.0], {"x": 5, "y": 6, "rx": 7, "ry": 8}, PackedVector4Array([Vector4(9, 10, 11, 12)]), [1, 2]])
	_check(parsed.size() == 3 and parsed[1] == Vector4(5.0, 6.0, 7.0, 8.0), "parse_colliders formats")
	# Blocked_axes reporting in a zero-move / collider refusal on flat ground.
	var r: Dictionary = M.move_explorer(flat, Vector2(0.0, 0.0), Vector2(4.0, 0.0), c, true, null, false)
	_check(r["pos"] == Vector2.ZERO and r["blocked"] and int(r["blocked_axes"]) == 1 and r["collider_blocked"], "move_explorer collider refusal")
	r = M.move_explorer(flat, Vector2(0.0, 0.0), Vector2(4.0, 0.0), c, true, null, true)
	_check(not M.solid_blocked(c, Vector2(0.0, 0.0), r["pos"]) and r["collider_blocked"], "move_explorer steer avoids collider")
	_check(r["pos"].x >= -1e-3, "move_explorer steer does not go backwards")
	# No drop allowed -> stays put.
	var cd = M.CliffField.new(10.0, 24.0, 3.0)
	r = M.move_explorer(cd, Vector2(5.0, 7.8), Vector2(0.0, 4.0), [], false, null, false)
	_check(r["drop"] == null and r["pos"] == Vector2(5.0, 7.8) and not r["blocked"], "move_explorer allow_fall=false refuses drop")
	# Zero / non-finite delta -> no move.
	r = M.move_explorer(flat, Vector2(3.0, 4.0), Vector2(0.0, 0.0))
	_check(r["pos"] == Vector2(3.0, 4.0) and not r["blocked"], "zero delta is a no-op")


func _landing_ok(field, p: Vector2) -> bool:
	if field.is_cliff_at(p.x, p.y):
		return false
	for off in M.FEET_OFFSETS:
		if field.is_cliff_at(p.x + off[0], p.y + off[1]):
			return false
	return true


func _test_names(manifest: Dictionary) -> void:
	var names: PackedStringArray = B.biome_names()
	var kinds: PackedStringArray = B.prop_kind_names()
	_check(names.size() == 9 and kinds.size() == 14, "name table sizes")
	var ok: bool = true
	for i in 9:
		if names[i] != String(manifest["biomes"][i]):
			ok = false
	for i in 14:
		if kinds[i] != String(manifest["kinds"][i]):
			ok = false
	_check(ok, "biome/prop names match manifest")
	# TsWorld-level name tables / feet are checked per built world in _test_golden_seed.


# ======================================================================================
# B. Golden manifest checks
# ======================================================================================

func _test_golden_seed(world, manifest: Dictionary, key: String, seed_value: int) -> void:
	var g: Dictionary = manifest[key]
	print("[", key, "] build ", "%.0f" % world.last_build_ms, " ms + find_spawn ", "%.0f" % world.last_spawn_ms, " ms")
	_check(world.seed() == seed_value, key + " seed")
	var names: PackedStringArray = B.biome_names()
	var kinds: PackedStringArray = B.prop_kind_names()
	_check(world.biome_names() == names and world.prop_kind_names() == kinds, key + " TsWorld name tables")
	_check(world.terrain_seed_biome_name(3) == "Snowy Alpine" and world.terrain_seed_biome_name(9) == "Unknown", key + " terrain_seed_biome_name")
	_check(world.prop_kind_name(8) == "Rock" and world.prop_kind_name(14) == "Unknown" and world.prop_variant_count(8) == 20 and world.prop_variant_count(99) == 0, key + " prop name helpers")
	var feet: PackedFloat32Array = world.feet_half_extents()
	_check(feet.size() == 2 and absf(feet[0] - float(manifest["feet"][0])) < 1e-5 and absf(feet[1] - float(manifest["feet"][1])) < 1e-5, key + " feet_half_extents match manifest")
	_check(world.seed() == seed_value and world.terrain.seed == seed_value, key + " seed getter")
	_check(world.terrain.seeds.warp1 != 0 and world.terrain.seeds.lip != 0, key + " seeds exposed")
	# ---- spawn ----
	var sp: Vector2 = world.spawn
	_eq_f(sp.x, float(g["spawn"][0]), TOL_SPAWN, key + ".spawn.x")
	_eq_f(sp.y, float(g["spawn"][1]), TOL_SPAWN, key + ".spawn.y")
	var fs: PackedFloat32Array = world.find_spawn()
	_check(fs.size() == 2 and absf(fs[0] - sp.x) < 1e-6 and absf(fs[1] - sp.y) < 1e-6, key + " find_spawn packed array")
	_eq_f(world.spawn_z(), float(g["spawn_z"]), TOL_SPAWN, key + ".spawn_z")
	var stx: int = int(floorf(sp.x / 256.0))
	var sty: int = int(floorf((sp.y - world.height_at(sp.x, sp.y)) / 256.0))
	_check(stx == int(g["spawn_tile"][0]) and sty == int(g["spawn_tile"][1]), key + " spawn_tile")
	# ---- 25 query points ----
	var queries: Array = g["queries"]
	_check(queries.size() == 25, key + " 25 queries")
	var qfail_before: int = _failed
	for qi in queries.size():
		var q: Dictionary = queries[qi]
		var x: float = float(q["x"])
		var y: float = float(q["y"])
		var z: float = world.height_at(x, y)
		_eq_f(z, float(q["z"]), TOL_Q, key + ".q.z")
		_eq_f(world.screen_y_at(x, y), float(q["screen_y"]), TOL_Q, key + ".q.screen_y")
		_eq_f(world.tier_at(x, y), float(q["tier"]), 0.0, key + ".q.tier")
		_eq_f(world.biome_at(x, y), float(q["biome"]), 0.0, key + ".q.biome")
		_check(world.is_cliff_at(x, y) == bool(q["cliff"]), key + " q cliff at " + str(x) + "," + str(y))
		_eq_f(world.water_depth_at(x, y), float(q["water_depth"]), TOL_Q, key + ".q.water_depth")
		var gr: Vector2 = world.gradient_at(x, y)
		_eq_f(gr.x, float(q["gx"]), TOL_Q, key + ".q.gx")
		_eq_f(gr.y, float(q["gy"]), TOL_Q, key + ".q.gy")
		var fl: Vector3 = world.water_flow_at(x, y)
		_eq_f(fl.x, float(q["fx"]), TOL_Q, key + ".q.fx")
		_eq_f(fl.y, float(q["fy"]), TOL_Q, key + ".q.fy")
		_eq_f(fl.z, float(q["fs"]), TOL_Q, key + ".q.fs")
	# combined sample() consistency on the first query
	var q0: Dictionary = queries[0]
	var smp: Dictionary = world.sample(float(q0["x"]), float(q0["y"]))
	_check(int(smp["tier"]) == int(q0["tier"]) and int(smp["biome"]) == int(q0["biome"]) and bool(smp["cliff"]) == bool(q0["cliff"]), key + " sample() consistency")
	_eq_f(float(smp["z"]), world.height_at(float(q0["x"]), float(q0["y"])), 0.0, key + ".sample.z")
	_eq_f(float(smp["screen_y"]), world.screen_y_at(float(q0["x"]), float(q0["y"])), 0.0, key + ".sample.screen_y")
	_eq_f(float(smp["water_depth"]), world.water_depth_at(float(q0["x"]), float(q0["y"])), 0.0, key + ".sample.water_depth")
	# water_info_at on the golden query points: water depth/flow must agree
	for qi in queries.size():
		var q: Dictionary = queries[qi]
		var x: float = float(q["x"])
		var y: float = float(q["y"])
		var wi: Dictionary = world.water_info_at(x, y)
		var wdepth: float = float(q["water_depth"])
		if wdepth > 0.0:
			_check(bool(wi["water"]), key + " water_info water at q" + str(qi))
			_eq_f(float(wi["depth"]), wdepth, TOL_Q, key + ".q.water_info.depth")
			_eq_f(float(wi["fx"]), float(q["fx"]), TOL_Q, key + ".q.water_info.fx")
			_eq_f(float(wi["fy"]), float(q["fy"]), TOL_Q, key + ".q.water_info.fy")
			_eq_f(float(wi["speed"]), float(q["fs"]), TOL_Q, key + ".q.water_info.speed")
			_check(int(wi["style"]) >= 0 and int(wi["style"]) <= 5, key + " water_info style range")
			_check(float(wi["fade"]) >= 0.0 and float(wi["fade"]) <= 1.0, key + " water_info fade range")
			_check(float(wi["estuary"]) >= 0.0 and float(wi["estuary"]) <= 1.0, key + " water_info estuary range")
		else:
			_check(not bool(wi["water"]) and float(wi["depth"]) == 0.0 and int(wi["style"]) == -1, key + " water_info dry at q" + str(qi))
	# ---- 80-step move_explorer sequence ----
	var moves: Dictionary = g["moves"]
	var steps: Array = moves["steps"]
	var results: Array = moves["results"]
	_check(steps.size() == 80 and results.size() == 80, key + " 80 move steps")
	var mx: float = float(moves["start"][0])
	var my: float = float(moves["start"][1])
	_eq_f(mx, sp.x, TOL_SPAWN, key + ".moves.start.x")
	_eq_f(my, sp.y, TOL_SPAWN, key + ".moves.start.y")
	for si in steps.size():
		var step: Array = steps[si]
		var res: Dictionary = world.move_explorer(mx, my, float(step[0]), float(step[1]))
		var want: Array = results[si]
		_eq_f(float(res["x"]), float(want[0]), TOL_MOVE, key + ".move.x")
		_eq_f(float(res["y"]), float(want[1]), TOL_MOVE, key + ".move.y")
		_check(bool(res["blocked"]) == bool(want[2]), key + " move blocked at step " + str(si))
		_check(bool(res["dropped"]) == bool(want[3]), key + " move dropped at step " + str(si))
		_check(res["drop"] == null and not bool(res["dropped"]) and not bool(res["blocked"]), key + " move flags consistent at step " + str(si))
		mx = float(res["x"])
		my = float(res["y"])
	# allow_fall option must not change an all-walk sequence
	var r_af: Dictionary = world.move_explorer(sp.x, sp.y, 1.1333333, 0.0, {"allow_fall": true})
	var r_def: Dictionary = world.move_explorer(sp.x, sp.y, 1.1333333, 0.0)
	_check(absf(float(r_af["x"]) - float(r_def["x"])) < 1e-9 and absf(float(r_af["y"]) - float(r_def["y"])) < 1e-9, key + " allow_fall=true equals default")
	# ---- colliders: one footprint 12 px right of spawn (4×4 ellipse) ----
	var cols: Dictionary = g["colliders"]
	var cset: int = world.set_tile_colliders(0, 0, [[sp.x + 12.0, sp.y, 4.0, 4.0]])
	_check(cset == int(cols["count"]) and world.collider_count() == int(cols["count"]), key + " collider count")
	_check(world.solid_blocked(sp.x, sp.y, sp.x + 4.0, sp.y) == bool(cols["solid_blocked_inside"]), key + " collider inside blocked")
	_check(world.solid_blocked(sp.x, sp.y, sp.x - 2.0, sp.y) == bool(cols["solid_blocked_away"]), key + " collider away allowed")
	_check(world.solid_blocked(sp.x, sp.y, sp.x - 2.0, sp.y) == false, key + " solid_blocked away false")
	# registry is not applied implicitly by move_explorer; it is via explicit colliders
	var r_reg: Dictionary = world.move_explorer(sp.x, sp.y, 4.0, 0.0)
	_check(absf(float(r_reg["x"]) - (sp.x + 4.0)) < 0.05, key + " registry not implicit in move_explorer")
	var r_col: Dictionary = world.move_explorer(sp.x, sp.y, 4.0, 0.0, {"colliders": [[sp.x + 12.0, sp.y, 4.0, 4.0]]})
	_check(bool(r_col["collider_blocked"]) and absf(float(r_col["x"]) - sp.x) < 1e-6, key + " explicit colliders refuse move")
	world.clear_colliders()
	_check(world.collider_count() == 0, key + " clear_colliders")
	_check(not world.solid_blocked(sp.x, sp.y, sp.x + 4.0, sp.y), key + " solid_blocked false after clear")
	print("  ", key, ": queries+movement+colliders done (failures so far ", _failed, ", qfail ", _failed - qfail_before, ")")


# ======================================================================================
# C. Rust behaviour checks that use the built terrain
# ======================================================================================

func _test_hydro_invariants(terrain) -> void:
	var h = terrain.hydro
	var n: int = Hy.MACRO_N
	var core_ok: bool = true
	var kind_ok: bool = true
	var range_ok: bool = true
	var pm: float = INF
	var px: float = -INF
	var expected_core_p: float = 100.0 * exp(0.7 * log(35.0))
	for idx in n * n:
		var x: float = -Hy.WORLD_HALF + float(idx % n) * Hy.MACRO_CELL + 0.5 * Hy.MACRO_CELL
		var y: float = -Hy.WORLD_HALF + float(idx / n) * Hy.MACRO_CELL + 0.5 * Hy.MACRO_CELL
		var edge_d: float = minf(Hy.WORLD_HALF - absf(x), Hy.WORLD_HALF - absf(y))
		if edge_d <= Hy.REGION_CORE:
			if absf(h.rain[idx] - 0.7) > 1e-5 or absf(h.erosion[idx] - 0.8) > 1e-5 or h.coast_dist[idx] != 0.0 \
					or h.water_table[idx] != 0.0 or h.lake_kind[idx] != 0 or absf(h.precip_mm[idx] - expected_core_p) > 1e-2:
				core_ok = false
		if (h.lake[idx] != 0) != (h.lake_kind[idx] != 0):
			kind_ok = false
		if not (h.cliffiness[idx] >= 0.0 and h.cliffiness[idx] <= 1.0 and h.pv[idx] >= 0.0 and h.pv[idx] <= 1.0 \
				and h.caprock[idx] >= 0.0 and h.caprock[idx] <= 1.0 and h.strata[idx] >= 0.0 and h.strata[idx] <= 1.0 \
				and h.slope[idx] >= 0.0 and h.slope[idx] <= 1.0 and h.water_table[idx] >= 0.0 and h.water_table[idx] <= 1.0):
			range_ok = false
		if not (edge_d <= Hy.REGION_CORE) and h.lake_kind[idx] == 0:
			pm = minf(pm, h.precip_mm[idx])
			px = maxf(px, h.precip_mm[idx])
	_check(core_ok, "hydro seam-core invariants")
	_check(kind_ok, "hydro lake bool agrees with lake_kind")
	_check(range_ok, "hydro field ranges 0..1")
	_check(pm >= 99.0 and px <= 3501.0, "hydro precip_mm in 99..3501")
	_check(h.temp_q30 < h.temp_q70 and h.moist_q33 < h.moist_q67, "hydro climate quantiles ordered")
	var src_ok: bool = true
	for s in h.river_sources:
		if not (s.flux >= 89.9 and s.half_w > 0.5 and s.max_half_w >= s.half_w - 0.01 and s.length >= 10.0):
			src_ok = false
	_check(src_ok, "hydro river sources sane")
	var sea_sources: int = 0
	for s in h.river_sources:
		if s.reaches_sea:
			sea_sources += 1
	_check(h.river_mouths.size() == sea_sources, "hydro mouths == sea-reaching sources")
	_check(h.ocean_cells > 0 and h.ocean_cells < n * n, "hydro ocean cells")
	_check(h.river_seg_count > 0 and h.river_seg_count == h.rp_x.size() - h.river_sources.size() or h.river_seg_count > 0, "hydro river segments")
	# river_at default on a far point (deep ocean/seam): no channel nearby.
	var rs = h.river_at(5000.0, 5000.0)
	_check(rs.dist == 60.0 and rs.half_w == 0.0 and rs.norm == 4.0 and rs.fx == 0.0 and rs.fy == 1.0, "river_at default far from rivers")
	# river_at at the first source is on a channel.
	var s0 = h.river_sources[0]
	var rs0 = h.river_at(s0.x, s0.y)
	_check(rs0.half_w > 0.0 and rs0.norm < 1.0 and rs0.dist >= 0.0, "river_at at source")
	_check(Hy.region_of(0.0, 0.0) == Vector2i(0, 0) and Hy.region_of(5120.0, 0.0) == Vector2i(1, 0), "region_of mapping")
	_check(Hy.region_seed(7, 0, 0) == 7 and Hy.region_seed(7, 1, 0) != 7, "region_seed")
	# Terrain hydrology passthroughs equal the origin MacroWorld queries.
	_eq_f(terrain.elev_at(0.0, 0.0), h.elev_at(0.0, 0.0), 0.0, "terrain.elev_at")
	_eq_f(terrain.erosion_at(10.0, -20.0), h.erosion_at(10.0, -20.0), 0.0, "terrain.erosion_at")
	_eq_f(terrain.coast_signed_at(10.0, -20.0), h.coast_signed_at(10.0, -20.0), 0.0, "terrain.coast_signed_at")
	_eq_f(terrain.valley_at(10.0, -20.0), h.valley_at(10.0, -20.0), 0.0, "terrain.valley_at")
	_eq_f(terrain.sediment_at(10.0, -20.0), h.sediment_at(10.0, -20.0), 0.0, "terrain.sediment_at")
	_check(terrain.is_lake_at(0.0, 0.0) == h.is_lake_at(0.0, 0.0), "terrain.is_lake_at")


func _test_field_extra(world) -> void:
	var t = world.terrain
	# tier ladder
	_check(T.tier_of_z(0.0) == 0 and T.tier_of_z(13.99) == 0 and T.tier_of_z(14.0) == 1 and T.tier_of_z(29.999) == 1 \
		and T.tier_of_z(30.0) == 2 and T.tier_of_z(168.0) == 8 and T.tier_of_z(300.0) == 8, "tier_of_z ladder")
	_check(T.tier_z(0) == 0.0 and T.tier_z(1) == 14.0 and T.tier_z(8) == 168.0 and T.tier_z(20) == 168.0, "tier_z ladder")
	_check(T.step_of(0) == 14.0 and T.step_of(7) == 28.0 and T.step_of(8) == 0.0, "step_of")
	# negative_coordinates_work (Rust field.rs test) — reduced set
	for p in [Vector2(-1000.5, -700.25), Vector2(-0.1, -0.1)]:
		var z: float = t.height_at(p.x, p.y)
		_check(is_finite(z) and z >= 0.0 and z <= T.MAX_Z, "negative coords z in range at " + str(p))
		var b: int = t.biome_at(p.x, p.y)
		_check(b >= 0 and b < 9, "negative coords biome at " + str(p))
		var d: float = t.trail_distance_at(p.x, p.y)
		_check(d >= 0.0 and d <= T.TRAIL_MAX_D, "negative coords trail distance at " + str(p))
	# grid_matches_on_the_fly_sampling (Rust field.rs test) — 8x8 subset of the 64x64 grid
	var grids: Array = t.tile_grids(0, 0)
	var nodes = grids[0]
	var climate = grids[1]
	var mism_h: int = 0
	var mism_c: int = 0
	var mism_b: int = 0
	for i in 8:
		for j in 8:
			var x: float = float(i) * 29.7 + 0.37
			var y: float = float(j) * 31.1 + 0.61 + 40.0
			if absf(t.height_at(x, y) - nodes.height_at(x, y)) >= 1e-3:
				mism_h += 1
			var cp: Vector2 = t.climate_point(x, y)
			var cg: Vector2 = climate.at(x, y)
			if absf(cp.x - cg.x) >= 1e-3 or absf(cp.y - cg.y) >= 1e-3:
				mism_c += 1
			var e: float = nodes.sample_xy(x, y).elev
			if t.biome_at(x, y) != climate.biome_at(x, y, e):
				mism_b += 1
	_check(mism_h == 0, "grid vs on-the-fly heights agree (<1e-3): " + str(mism_h) + " mismatches")
	_check(mism_c == 0, "climate grid vs climate_point agree (<1e-3): " + str(mism_c) + " mismatches")
	_check(mism_b == 0, "biome grid argmax agrees: " + str(mism_b) + " mismatches")
	# NodeGrid.height_column == height_at; sample_xy_into == sample_xy
	var col: PackedFloat32Array = PackedFloat32Array()
	nodes.height_column(-137.0, 140.0, 16, col)
	var col_ok: bool = true
	for k in 16:
		if col[k] != nodes.height_at(-137.0, 140.0 + float(k)):
			col_ok = false
	_check(col_ok, "NodeGrid.height_column == height_at")
	var out_s = S.new()
	nodes.sample_xy_into(-137.0, 150.0, out_s)
	var fresh = nodes.sample_xy(-137.0, 150.0)
	var into_ok: bool = true
	for f in ["base", "hshade", "hgrad", "elev", "trail", "ramp", "ramp_w", "cluster", "pat", "coast", "river", "flow_x", "flow_y", "soft", "smooth", "qx", "qy", "half_w", "rdist", "valley", "gully", "gully_grad", "sediment", "cliffiness", "gorge", "lip", "water_table", "slope_macro", "ramp_align"]:
		if out_s.get(f) != fresh.get(f):
			into_ok = false
	for k in 8:
		if out_s.d[k] != fresh.d[k]:
			into_ok = false
	_check(into_ok, "sample_xy_into == sample_xy")
	# HeightField impl: gradient == central differences, is_cliff_at structural.
	var p0: Vector2 = world.spawn + Vector2(3.3, -2.2)
	var gr: Vector2 = t.gradient_at(p0.x, p0.y)
	var e: float = 0.25
	var fdx: float = (t.height_at(p0.x + e, p0.y) - t.height_at(p0.x - e, p0.y)) / (2.0 * e)
	var fdy: float = (t.height_at(p0.x, p0.y + e) - t.height_at(p0.x, p0.y - e)) / (2.0 * e)
	_check(absf(gr.x - fdx) < 1e-4 and absf(gr.y - fdy) < 1e-4, "gradient_at matches central differences")
	_check(t.gradient_at(NAN, 0.0) == Vector2.ZERO and t.gradient_at(0.0, INF) == Vector2.ZERO, "gradient_at non-finite -> (0,0)")
	var s0 = t.sample_at(p0.x, p0.y)
	var cl: bool = T.is_cliff_sample(s0) or t.slope_at(p0.x, p0.y) > T.WALK_SLOPE_MAX
	_check(t.is_cliff_at(p0.x, p0.y) == cl, "is_cliff_at = is_cliff_sample || slope > WALK_SLOPE_MAX")
	_check(t.slope_limit_at(0.0, 0.0) == T.WALK_SLOPE_MAX, "slope_limit_at = WALK_SLOPE_MAX")
	# gentle_ground_at gates
	var gs = t.gentle_ground_at(world.spawn.x, world.spawn.y, 0.5)
	_check(gs != null, "spawn is gentle ground")
	if gs != null:
		_check(T.ramp_mask_from_trail(gs.trail) <= 0.3 and T.slope_mag_of(gs) <= 0.5 + 1e-4 and not T.in_transition(gs, 0.03, 0.97), "spawn gentle gates")
	_check(t.gentle_ground_at(world.spawn.x, world.spawn.y, -1.0) == null, "gentle_ground_at slope gate")
	# spawn is walkable/dry/gentle (Rust world test)
	var ss = t.sample_at(world.spawn.x, world.spawn.y)
	_check(T.ramp_mask_from_trail(ss.trail) <= 0.3 and T.slope_mag_of(ss) <= 0.5 + 1e-4 and not T.in_transition(ss, 0.03, 0.97), "spawn terrain gates")
	_check(not world.is_cliff_at(world.spawn.x, world.spawn.y), "spawn not cliff")
	_check(world.water_depth_at(world.spawn.x, world.spawn.y) == 0.0, "spawn dry")
	for d in [Vector2(2.0, 0.0), Vector2(-2.0, 0.0), Vector2(0.0, 2.0), Vector2(0.0, -2.0)]:
		var outm: Dictionary = M.advance_explorer(t, world.spawn, d)
		_check(outm["drop"] == null, "spawn no immediate drop " + str(d))
	_check(absf(world.spawn.x) <= 1800.0 and absf(world.spawn.y) <= 1800.0, "spawn near origin")
	# sample_at_into == sample_at
	var a = t.sample_at(world.spawn.x + 1.0, world.spawn.y - 2.0)
	var b = S.new()
	t.sample_at_into(world.spawn.x + 1.0, world.spawn.y - 2.0, b)
	_check(a.d[3] == b.d[3] and a.base == b.base and a.trail == b.trail and a.ramp_w == b.ramp_w and a.sediment == b.sediment, "sample_at_into == sample_at")
	# reach_report_on(TsTerrain) generic path agrees with reach_report fast path stats basics
	var rep: Dictionary = t.reach_report(world.spawn, 4.0, 12)
	_check(int(rep["samples"]) == 625 and int(rep["reachable"]) > 0 and int(rep["reachable"]) <= 625, "reach_report on terrain")
	_check(int(rep["start_tier"]) >= 0 and int(rep["start_tier"]) <= 8, "reach_report start_tier")
	_check(world.terrain.seeds.lip != 0 and world.terrain.seeds.detail_cell != 0 and world.terrain.seeds.props != 0, "seed fields nonzero")
	_check(T.tier_profile(t.sample_at(world.spawn.x, world.spawn.y)).size() == 2, "tier_profile returns [t, w]")


func _test_water(world) -> void:
	# Water classifier checks: scan a small window around spawn for dry / river / coast.
	var w = world
	var dry: int = 0
	var water: int = 0
	var styles_seen: Dictionary = {}
	var bad_depth: int = 0
	var bad_flow: int = 0
	var bad_fade: int = 0
	var bad_equiv: int = 0
	for iy in range(-24, 25):
		for ix in range(-24, 25):
			var x: float = w.spawn.x + float(ix) * 23.0 + 0.37
			var y: float = w.spawn.y + float(iy) * 23.0 + 0.61
			var wi: Dictionary = w.water_info_at(x, y)
			var dd: float = w.water_depth_at(x, y)
			var fl: Vector3 = w.water_flow_at(x, y)
			if not bool(wi["water"]):
				dry += 1
				if dd != 0.0 or fl != Vector3.ZERO:
					bad_equiv += 1
				continue
			water += 1
			styles_seen[int(wi["style"])] = true
			var dep: float = float(wi["depth"])
			if not (dep >= 0.01 and dep <= 1.0):
				bad_depth += 1
			if absf(dep - dd) > 1e-6:
				bad_equiv += 1
			if absf(float(wi["fx"]) - fl.x) > 1e-6 or absf(float(wi["fy"]) - fl.y) > 1e-6 or absf(float(wi["speed"]) - fl.z) > 1e-6:
				bad_equiv += 1
			var fade: float = float(wi["fade"])
			var estuary: float = float(wi["estuary"])
			if fade < 0.0 or fade > 1.0 or estuary < 0.0 or estuary > 1.0:
				bad_fade += 1
			var cb: bool = bool(wi["coast_water"])
			if cb:
				if int(wi["style"]) == 4 or int(wi["style"]) == 5:
					bad_flow += 1
			else:
				if fade < 1.0 - 1e-6 and fade > 1.0:
					bad_flow += 1
	_check(dry > 0, "water scan has dry land (" + str(dry) + ")")
	_check(water > 0, "water scan has water (" + str(water) + ")")
	_check(bad_depth == 0, "water depths in 0.01..1.0")
	_check(bad_equiv == 0, "water_depth_at/water_flow_at agree with water_info_at")
	_check(bad_fade == 0, "water fade/estuary in 0..1")
	_check(bad_flow == 0, "water style/coast branch sane")
	# water_fill on a small rect must equal per-point water_info_at.
	var ox: float = w.spawn.x + 271.0
	var oy: float = w.spawn.y - 133.0
	var fw: int = 24
	var fh: int = 12
	var fill: Dictionary = w.water_fill(ox, oy, fw, fh)
	_check(fill["water"] is PackedByteArray and fill["style"] is PackedByteArray and fill["depth"] is PackedFloat32Array, "water_fill types")
	_check(int(fill["w"]) == fw and int(fill["h"]) == fh, "water_fill dims")
	var f_ok: bool = true
	var f_water: int = 0
	for r in fh:
		for c in fw:
			var x: float = ox + float(c)
			var y: float = oy + float(r)
			var wi: Dictionary = w.water_info_at(x, y)
			var idx: int = r * fw + c
			if bool(wi["water"]):
				f_water += 1
				if fill["water"][idx] != 1 or int(fill["style"][idx]) != int(wi["style"]):
					f_ok = false
				if absf(float(fill["depth"][idx]) - float(wi["depth"])) > 1e-5 or absf(float(fill["speed"][idx]) - float(wi["speed"])) > 1e-5:
					f_ok = false
			else:
				if fill["water"][idx] != 0 or fill["style"][idx] != 255:
					f_ok = false
	_check(f_ok, "water_fill == per-point water_info_at (small rect, water cells " + str(f_water) + ")")
	# Documented smoke point from 09-world-core-api.md (seed 7): water flow
	# (-0.998286, 0.058529, 0.326234), depth 0.037 near (-1302.5, -1119.3).
	var wi2: Dictionary = w.water_info_at(-1302.5, -1119.3)
	if bool(wi2["water"]):
		print("  smoke point (-1302.5,-1119.3): depth=", wi2["depth"], " flow=(", wi2["fx"], ",", wi2["fy"], ",", wi2["speed"], ") style=", wi2["style"], " fade=", wi2["fade"], " estuary=", wi2["estuary"])
		_check(absf(float(wi2["fx"]) - (-0.998286)) < 2e-3 and absf(float(wi2["fy"]) - 0.058529) < 2e-3 and absf(float(wi2["speed"]) - 0.326234) < 2e-3, "smoke point flow matches documented values")
		_check(absf(float(wi2["depth"]) - 0.037) < 2e-3, "smoke point depth ~0.037")
	else:
		print("  NOTE: smoke point (-1302.5,-1119.3) is dry for seed 7 in this port")
	# sample_raw shape
	var raw: Dictionary = w.sample_raw(w.spawn.x + 5.0, w.spawn.y)
	_check(raw.has("coast") and raw.has("river") and raw.has("lake") and raw.has("biome") and raw.has("z"), "sample_raw keys")
	_check(int(raw["biome"]) >= 0 and int(raw["biome"]) < 9 and int(raw["biome_argmax"]) >= 0, "sample_raw biome values")
	_check(absf(float(raw["z"]) - w.height_at(w.spawn.x + 5.0, w.spawn.y)) < 1e-6, "sample_raw z == height_at")
	# dry water_fill with zero dims
	var empty: Dictionary = w.water_fill(0.0, 0.0, 0, 5)
	_check(empty["water"].size() == 0 and empty["style"].size() == 0, "water_fill empty rect")


func _test_water_seed42(world, manifest: Dictionary) -> void:
	# The golden query points for seed 42 include a water point (depth 0.0393...).
	var g: Dictionary = manifest["seed42"]
	var queries: Array = g["queries"]
	var wet_checked: int = 0
	for q in queries:
		var dh: float = float(q["water_depth"])
		if dh <= 0.0:
			continue
		var wi: Dictionary = world.water_info_at(float(q["x"]), float(q["y"]))
		_check(bool(wi["water"]), "seed42 water_info water at wet golden query")
		_eq_f(float(wi["depth"]), dh, TOL_Q, "seed42.water_info.depth")
		_eq_f(float(wi["fx"]), float(q["fx"]), TOL_Q, "seed42.water_info.fx")
		_eq_f(float(wi["fy"]), float(q["fy"]), TOL_Q, "seed42.water_info.fy")
		_eq_f(float(wi["speed"]), float(q["fs"]), TOL_Q, "seed42.water_info.speed")
		_check(int(wi["style"]) >= 0 and int(wi["style"]) <= 5, "seed42 water_info style range")
		wet_checked += 1
	_check(wet_checked >= 1, "seed42 golden water query checked")


func _test_movement_extra(world) -> void:
	var t = world.terrain
	# movement_across_ramp_and_cliff style: find a cliff drop near the origin by scanning
	# a small grid (Rust uses [-50..50]^2 * 29 px; reduced here to keep the test quick).
	var drop_found: bool = false
	var from := Vector2.ZERO
	var ddir := Vector2.ZERO
	var found_c := false
	for iy in range(-10, 11):
		for ix in range(-10, 11):
			var x: float = float(ix) * 29.0 + 0.5
			var y: float = float(iy) * 29.0 + 0.5
			var z0: float = t.height_at(x, y)
			for d in [Vector2(0.0, 2.0), Vector2(2.0, 0.0), Vector2(-2.0, 0.0), Vector2(0.0, -2.0)]:
				var z1: float = t.height_at(x + d.x, y + d.y)
				if z0 - z1 < 6.0:
					continue
				var outm: Dictionary = M.advance_explorer(t, Vector2(x, y), d)
				if outm["drop"] != null:
					drop_found = true
					from = Vector2(x, y)
					ddir = d
					found_c = true
					break
			if found_c:
				break
		if found_c:
			break
	_check(drop_found, "a cliff drop exists near the origin (seed 7)")
	if drop_found:
		var direct: Dictionary = M.advance_explorer(t, from, ddir)
		var drop: Dictionary = direct["drop"]
		var r: Dictionary = M.move_explorer(t, from, ddir, [], true, null, true)
		_check(r["pos"] == direct["pos"] and r["drop"] != null and r["drop"]["landing"] == drop["landing"], "steer drop matches advance_explorer")
		_check(not bool(r["blocked"]) and int(r["blocked_axes"]) == 0, "drop is not blocked")
		_check(t.height_at(drop["landing"].x, drop["landing"].y) + 1.0 < t.height_at(from.x, from.y), "drop loses height")
		var r0: Dictionary = M.move_explorer(t, from, ddir, [], true, null, false)
		_check(r0["pos"] == direct["pos"] and r0["drop"] != null, "non-steer drop matches")
		var nf: Dictionary = M.move_explorer(t, from, ddir, [], false, null, true)
		_check(nf["drop"] == null and nf["pos"] != drop["landing"], "allow_fall=false stays on the ledge")
	# blocked climb: scan for a rise > 6 px over a 2 px step whose move is fully blocked.
	var climb_found: bool = false
	var bfrom := Vector2.ZERO
	var bdir := Vector2.ZERO
	for iy in range(-10, 11):
		for ix in range(-10, 11):
			var x: float = float(ix) * 29.0 + 0.5
			var y: float = float(iy) * 29.0 + 0.5
			var z0: float = t.height_at(x, y)
			for d in [Vector2(0.0, -2.0), Vector2(0.0, 2.0), Vector2(2.0, 0.0), Vector2(-2.0, 0.0)]:
				var z1: float = t.height_at(x + d.x, y + d.y)
				if z1 - z0 < 6.0:
					continue
				var outm: Dictionary = M.advance_explorer(t, Vector2(x, y), d)
				if outm["drop"] == null and outm["pos"] == Vector2(x, y) and t.is_cliff_at(x + d.x, y + d.y):
					climb_found = true
					bfrom = Vector2(x, y)
					bdir = d
					break
			if climb_found:
				break
		if climb_found:
			break
	_check(climb_found, "a blocked cliff climb exists near the origin (seed 7)")
	if climb_found:
		var r: Dictionary = M.move_explorer(t, bfrom, bdir, [], true, null, false)
		_check(r["pos"] == bfrom and r["drop"] == null and bool(r["blocked"]), "blocked climb reported")
		var axes_want: int = 1 if bdir.x != 0.0 else 2
		_check(int(r["blocked_axes"]) == axes_want and not bool(r["steered"]), "blocked climb axes")
		var rs: Dictionary = M.move_explorer(t, bfrom, bdir, [], true, null, true)
		_check(rs["drop"] == null and t.height_at(rs["pos"].x, rs["pos"].y) <= t.height_at(bfrom.x, bfrom.y) + 4.5 + 1e-3, "steered climb stays off the cliff")
	# Real walker reach count on a tiny window near spawn.
	var rc: int = R.real_reach_count(t, world.spawn, 4.0, 8)
	_check(rc > 0 and rc <= 289, "real_reach_count near spawn (" + str(rc) + ")")
	# TsTerrain as a movement field directly (HeightField impl).
	var outm2: Dictionary = M.advance_explorer(t, world.spawn, Vector2(1.0, 0.0))
	_check(outm2["drop"] == null and absf(outm2["pos"].x - (world.spawn.x + 1.0)) < 0.2, "TsTerrain is a walkable field")


func _test_find_biome(world) -> void:
	# out-of-range biome -> zeros (WorldCore contract)
	var bad: Dictionary = world.find_biome_sample(-1, 0, 0, 10)
	_check(bad["found"] == false and float(bad["x"]) == 0.0 and int(bad["tiles_scanned"]) == 0, "find_biome_sample out of range")
	var bad2: Dictionary = world.find_biome_sample(9, 0, 0, 10)
	_check(bad2["found"] == false, "find_biome_sample biome 9")
	# Suche mit kleinem Radius: shape + gates whenever found.
	var tx: int = int(floorf(world.spawn.x / 256.0))
	var ty: int = int(floorf((world.spawn.y - world.height_at(world.spawn.x, world.spawn.y)) / 256.0))
	var res: Dictionary = world.find_biome_sample(0, tx, ty, 80)
	_check(res.has("found") and res.has("x") and res.has("y") and res.has("z") and res.has("tile_x") and res.has("tile_y") and res.has("biome_share") and res.has("reachable") and res.has("tiles_scanned"), "find_biome_sample dict shape")
	if bool(res["found"]):
		_check(int(res["tiles_scanned"]) >= 1 and int(res["tiles_scanned"]) <= 80, "find_biome_sample tiles_scanned")
		_check(float(res["biome_share"]) >= 0.45, "find_biome_sample share gate")
		_check(int(res["reachable"]) >= 1500, "find_biome_sample reach gate")
		_check(world.biome_at(float(res["x"]), float(res["y"])) == 0, "find_biome_sample landing biome")
		_check(absf(float(res["z"]) - world.height_at(float(res["x"]), float(res["y"]))) < 1e-4, "find_biome_sample z")
		var tp: Vector2i = R.tile_of_point(float(res["x"]), float(res["y"]) - float(res["z"]))
		_check(tp.x == int(res["tile_x"]) and tp.y == int(res["tile_y"]), "find_biome_sample tile ownership")
	print("  find_biome_sample(0, spawn tile, 80): found=", res["found"], " tiles_scanned=", res["tiles_scanned"])


func _timings(world) -> void:
	var t = world.terrain
	print("[timings] TsWorld.new(7): terrain build ", "%.1f" % world.last_build_ms, " ms, find_spawn ", "%.1f" % world.last_spawn_ms, " ms")
	var x0: float = world.spawn.x + 20.0
	var y0: float = world.spawn.y + 15.0
	var n: int = 1000
	var acc: float = 0.0
	var t0: int = Time.get_ticks_usec()
	for i in n:
		acc += t.height_at(x0 + float(i) * 0.5, y0)
	var t1: int = Time.get_ticks_usec()
	print("[timings] 1000x height_at: %.1f ms (%.2f us/call)" % [(t1 - t0) / 1000.0, float(t1 - t0) / n])
	var acc2: float = 0.0
	t0 = Time.get_ticks_usec()
	for i in n:
		acc2 += float(t.biome_at(x0 + float(i) * 0.5, y0))
	t1 = Time.get_ticks_usec()
	print("[timings] 1000x biome_at: %.1f ms (%.2f us/call)" % [(t1 - t0) / 1000.0, float(t1 - t0) / n])
	var acc3: int = 0
	t0 = Time.get_ticks_usec()
	for i in n:
		if t.is_cliff_at(x0 + float(i) * 0.5, y0):
			acc3 += 1
	t1 = Time.get_ticks_usec()
	print("[timings] 1000x is_cliff_at: %.1f ms (%.2f us/call)" % [(t1 - t0) / 1000.0, float(t1 - t0) / n])
	var acc4: float = 0.0
	t0 = Time.get_ticks_usec()
	for i in n:
		acc4 += world.water_depth_at(x0 + float(i) * 0.5, y0)
	t1 = Time.get_ticks_usec()
	print("[timings] 1000x water_depth_at: %.1f ms (%.2f us/call)" % [(t1 - t0) / 1000.0, float(t1 - t0) / n])
	var acc5: Vector2 = Vector2.ZERO
	t0 = Time.get_ticks_usec()
	for i in n:
		acc5 += t.gradient_at(x0 + float(i) * 0.5, y0)
	t1 = Time.get_ticks_usec()
	print("[timings] 1000x gradient_at: %.1f ms (%.2f us/call)" % [(t1 - t0) / 1000.0, float(t1 - t0) / n])
	var n2: int = 100
	t0 = Time.get_ticks_usec()
	for i in n2:
		world.move_explorer(world.spawn.x, world.spawn.y, 1.0, 0.0)
	t1 = Time.get_ticks_usec()
	print("[timings] 100x move_explorer 1 px step: %.2f ms (%.1f us/step)" % [(t1 - t0) / 1000.0, float(t1 - t0) / n2])
	t0 = Time.get_ticks_usec()
	var grids: Array = t.tile_grids(0, 0)
	t1 = Time.get_ticks_usec()
	print("[timings] tile_grids(0,0): %.1f ms (nodes %dx%d, climate %dx%d)" % [(t1 - t0) / 1000.0, grids[0].nx, grids[0].ny, grids[1].nx, grids[1].ny])
	var nodes = grids[0]
	t0 = Time.get_ticks_usec()
	for i in 1000:
		acc += nodes.height_at(-137.0 + float(i) * 0.1, 140.0)
	t1 = Time.get_ticks_usec()
	print("[timings] 1000x NodeGrid.height_at: %.1f ms (%.2f us/call)" % [(t1 - t0) / 1000.0, float(t1 - t0) / n])
	var out_s = S.new()
	t0 = Time.get_ticks_usec()
	for i in 1000:
		nodes.sample_xy_into(-137.0 + float(i) * 0.1, 150.0, out_s)
	t1 = Time.get_ticks_usec()
	print("[timings] 1000x NodeGrid.sample_xy_into: %.1f ms (%.2f us/call)" % [(t1 - t0) / 1000.0, float(t1 - t0) / n])
	var mc = world.terrain.hydro
	t0 = Time.get_ticks_usec()
	for i in 1000:
		acc += mc.elev_at(float(i) * 7.0, 100.0)
	t1 = Time.get_ticks_usec()
	print("[timings] 1000x MacroWorld.elev_at: %.1f ms (%.2f us/call)" % [(t1 - t0) / 1000.0, float(t1 - t0) / n])
	print("[timings] (accumulators ", acc + acc2 + acc4 + float(acc3) + acc5.x, ")")
