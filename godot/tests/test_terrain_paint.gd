extends SceneTree
## Headless goldens test for the pure-GDScript terrain painter (ts_paint.gd / ts_props.gd).
##
##   godot --headless --path godot --script tests/test_terrain_paint.gd
##
## For seeds 7 and 42 it builds `TsTerrain.new(seed)`, bakes the 3x3 tiles around spawn
## with `TsPaint.bake_tile_relief(terrain, tx, ty)` and compares against
## tests/golden/world (manifest.json + seed{N}_t{tx}_{ty}_pixels.rgba / _relief.rgba):
##   * pixels: exact match %, mismatch count, max channel diff
##   * relief: exact match %, max channel diff
##   * props: same count/order, kind/variant/biome exact, x/y/screen_y within FLOAT_TOL
## Pass thresholds (documented in docs/research/11c-gs-terrain-paint.md):
##   * pixel exact >= PIXEL_MIN_EXACT (99.5 %) per seed
##   * relief exact >= RELIEF_MIN_EXACT (99.99 %) per seed, max diff <= RELIEF_MAX_DIFF
##   * props: order + integer fields exact, floats within FLOAT_TOL
## Optional debugging env vars:
##   PAINT_SEED=7            only that seed
##   PAINT_TILES="tx,ty;tx,ty" only those tiles (applies to the selected seeds)
##   PAINT_PIXEL_REPORT=1    print the first mismatching pixels of each tile

const GOLDEN_DIR := "res://tests/golden/world/"
const SEEDS: Array[int] = [7, 42]

const PIXEL_MIN_EXACT := 0.995
const RELIEF_MIN_EXACT := 0.9999
const RELIEF_MAX_DIFF := 1
const FLOAT_TOL := 0.01


func _init() -> void:
	var manifest: Dictionary = JSON.parse_string(FileAccess.get_file_as_string(GOLDEN_DIR + "manifest.json"))
	if manifest == null:
		print("FAIL: cannot read manifest.json")
		quit(1)
		return
	var seeds: Array[int] = SEEDS.duplicate()
	var env_seed := OS.get_environment("PAINT_SEED")
	if env_seed != "":
		seeds = [int(env_seed)]
	var only_tiles: Array = []
	var env_tiles := OS.get_environment("PAINT_TILES")
	if env_tiles != "":
		for part: String in env_tiles.split(";"):
			var xy: PackedStringArray = part.split(",")
			if xy.size() == 2:
				only_tiles.append([int(xy[0]), int(xy[1])])
	var report_px := OS.get_environment("PAINT_PIXEL_REPORT") == "1"

	var all_ok := true
	for seed: int in seeds:
		var t0 := Time.get_ticks_msec()
		var terrain = TsTerrain.new(seed)
		var t_build := Time.get_ticks_msec() - t0
		var seed_key := "seed%d" % seed
		var sm: Dictionary = manifest[seed_key]
		var golden_tiles: Array = sm["tiles"]
		var tiles: Array = []
		for gt: Dictionary in golden_tiles:
			var tx: int = int(gt["tx"])
			var ty: int = int(gt["ty"])
			if only_tiles.size() > 0:
				var want := false
				for ot: Array in only_tiles:
					if int(ot[0]) == tx and int(ot[1]) == ty:
						want = true
				if not want:
					continue
			tiles.append(gt)
		print("=== seed %d: %d tiles, terrain build %d ms ===" % [seed, tiles.size(), t_build])
		var total_px := 0
		var total_px_bad := 0
		var total_rel := 0
		var total_rel_bad := 0
		var total_props := 0
		var total_props_bad := 0
		var max_px_diff := 0
		var max_rel_diff := 0
		var max_prop_diff := 0.0
		var bake_ms_total := 0
		var first := true
		for gt: Dictionary in tiles:
			var tx: int = int(gt["tx"])
			var ty: int = int(gt["ty"])
			var tag := "seed%d_t%d_%d" % [seed, tx, ty]
			var gp: PackedByteArray = FileAccess.get_file_as_bytes(GOLDEN_DIR + tag + "_pixels.rgba")
			var gr: PackedByteArray = FileAccess.get_file_as_bytes(GOLDEN_DIR + tag + "_relief.rgba")
			if gp.size() != 262144 or gr.size() != 262144:
				print("  FAIL %s: golden files missing/short" % tag)
				all_ok = false
				continue
			var tb := Time.get_ticks_msec()
			var res: Dictionary = TsPaint.bake_tile_relief(terrain, tx, ty)
			var ms := Time.get_ticks_msec() - tb
			bake_ms_total += ms
			var px: PackedByteArray = res["pixels"]
			var rel: PackedByteArray = res["relief"]
			var props: Array = res["props"]
			if px.size() != 262144 or rel.size() != 262144:
				print("  FAIL %s: baked size wrong (%d, %d)" % [tag, px.size(), rel.size()])
				all_ok = false
				continue
			# --- pixels ---
			var bad_px := 0
			var tile_max_diff := 0
			var first_bad: Array = []
			var seed_hash := 0
			var golden_hash := 0
			for i: int in 262144:
				var a: int = px[i]
				var b: int = gp[i]
				seed_hash = (seed_hash * 31 + a) & 0x7FFFFFFF
				golden_hash = (golden_hash * 31 + b) & 0x7FFFFFFF
				if a != b:
					var d: int = absi(a - b)
					if d > tile_max_diff:
						tile_max_diff = d
					if (i & 3) == 3:
						pass
					var pix := i >> 2
					# count each pixel once (channel 0 mismatch triggers the count)
					if (i & 3) == 0:
						bad_px += 1
						if report_px and first_bad.size() < 8:
							first_bad.append("(c%d,r%d) got (%d,%d,%d,%d) want (%d,%d,%d,%d)" % [pix & 255, pix >> 8, px[pix * 4], px[pix * 4 + 1], px[pix * 4 + 2], px[pix * 4 + 3], gp[pix * 4], gp[pix * 4 + 1], gp[pix * 4 + 2], gp[pix * 4 + 3]])
			if tile_max_diff > max_px_diff:
				max_px_diff = tile_max_diff
			# --- relief ---
			var bad_rel := 0
			var rel_diff := 0
			for i: int in 262144:
				var a2: int = rel[i]
				var b2: int = gr[i]
				if a2 != b2:
					if (i & 3) == 0:
						bad_rel += 1
					var dr: int = absi(a2 - b2)
					if dr > rel_diff:
						rel_diff = dr
			if rel_diff > max_rel_diff:
				max_rel_diff = rel_diff
			# --- props ---
			var props_ok := true
			var prop_note := ""
			var tile_prop_diff := 0.0
			var golden_props: Array = gt["props"]
			if golden_props.size() != props.size():
				props_ok = false
				prop_note = "count got %d want %d" % [props.size(), golden_props.size()]
			else:
				for i: int in props.size():
					var p: Dictionary = props[i]
					var g: Array = golden_props[i]
					if int(p["kind"]) != int(g[0]) or int(p["variant"]) != int(g[1]) or int(p["biome"]) != int(g[2]):
						props_ok = false
						prop_note = "item %d id mismatch got (%d,%d,%d) want (%d,%d,%d)" % [i, p["kind"], p["variant"], p["biome"], g[0], g[1], g[2]]
						break
					for j: int in 3:
						var key: String = ["x", "y", "screen_y"][j]
						var d2: float = absf(float(p[key]) - float(g[3 + j]))
						if d2 > tile_prop_diff:
							tile_prop_diff = d2
						if d2 > FLOAT_TOL:
							props_ok = false
							prop_note = "item %d %s diff %.5f" % [i, key, d2]
							break
					if not props_ok:
						break
			if tile_prop_diff > max_prop_diff:
				max_prop_diff = tile_prop_diff
			total_px += 65536
			total_px_bad += bad_px
			total_rel += 65536
			total_rel_bad += bad_rel
			total_props += golden_props.size()
			if not props_ok:
				total_props_bad += 1
			var px_exact: float = 100.0 * float(65536 - bad_px) / 65536.0
			print("  tile (%d,%d): bake %d ms | pixels exact %.3f%% (%d bad, max ch diff %d) | relief exact %.4f%% (%d bad, max diff %d) | props %s%s" % [tx, ty, ms, px_exact, bad_px, tile_max_diff, 100.0 * float(65536 - bad_rel) / 65536.0, bad_rel, rel_diff, "OK" if props_ok else "MISMATCH", "" if props_ok else " (" + prop_note + ")"])
			if report_px:
				for line: String in first_bad:
					print("      " + line)
			first = false
		if total_px == 0:
			all_ok = false
			continue
		var px_frac := float(total_px - total_px_bad) / float(total_px)
		var rel_frac := float(total_rel - total_rel_bad) / float(total_rel)
		var seed_ok := px_frac >= PIXEL_MIN_EXACT and rel_frac >= RELIEF_MIN_EXACT and total_props_bad == 0 and max_rel_diff <= RELIEF_MAX_DIFF
		print("  SEED %d SUMMARY: pixels exact %.4f%% (%d/%d bad, max diff %d) | relief exact %.4f%% (%d bad, max diff %d) | props %d items, %d tiles bad, max float diff %.6f | avg bake %.0f ms/tile | %s" % [seed, px_frac * 100.0, total_px_bad, total_px, max_px_diff, rel_frac * 100.0, total_rel_bad, max_rel_diff, total_props, total_props_bad, max_prop_diff, float(bake_ms_total) / maxf(float(tiles.size()), 1.0), "PASS" if seed_ok else "FAIL"])
		if not seed_ok:
			all_ok = false
	print("TERRAIN PAINT TEST: %s" % ("PASS" if all_ok else "FAIL"))
	quit(0 if all_ok else 1)
