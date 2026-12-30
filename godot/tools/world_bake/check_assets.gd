extends SceneTree
## Temporary headless check for godot/assets/player + godot/assets/world (not part of the repo).

const PlayerArt := preload("res://scripts/player_art.gd")

var failed := 0

func check(cond: bool, msg: String) -> void:
	if cond:
		print("PASS ", msg)
	else:
		failed += 1
		print("FAIL ", msg)

func _init() -> void:
	# ---- player 8-dir assets (assets/player, no tests/ dependency) ----
	check(FileAccess.file_exists("res://assets/player/atlas.png"), "assets/player/atlas.png exists")
	check(FileAccess.file_exists("res://assets/player/manifest.json"), "assets/player/manifest.json exists")
	for i in range(3):
		check(FileAccess.file_exists("res://assets/player/shadow_%d.png" % i), "assets/player/shadow_%d.png exists" % i)
	var m: Dictionary = PlayerArt.load_manifest()
	check(str(m.get("_path", "")) == "res://assets/player/manifest.json", "load_manifest picks res://assets/player/manifest.json (got %s)" % str(m.get("_path", "<none>")))
	check(PlayerArt.cell_size(m) == Vector2i(20, 32), "cell 20x32")
	var grid: Dictionary = PlayerArt.atlas_grid(m)
	check(int(grid.get("cols", 0)) == 6 and int(grid.get("rows", 0)) == 104, "grid 6x104 got %s" % str(grid))
	check(PlayerArt.anims_list(m).size() == 13, "13 clips")
	var tex = PlayerArt.atlas_texture(m)
	check(tex != null, "atlas texture loads from assets/player")
	if tex != null:
		check(tex.get_width() == 120 and tex.get_height() == 3328, "atlas 120x3328 got %dx%d" % [tex.get_width(), tex.get_height()])
	check(PlayerArt.frame_region(m, "Walk", 0, 5) == Rect2(100, 768, 20, 32), "frame_region Walk dir0 f5 = %s" % str(PlayerArt.frame_region(m, "Walk", 0, 5)))
	check(PlayerArt.frame_region(m, "Swim", 7, 0) == Rect2(0, 3328 - 32, 20, 32), "frame_region Swim dir7 f0 = %s" % str(PlayerArt.frame_region(m, "Swim", 7, 0)))
	check(PlayerArt.frame_region(m, 0, 4, 1) == Rect2(20, 128, 20, 32), "frame_region Idle idx0 dir4 f1 = %s" % str(PlayerArt.frame_region(m, 0, 4, 1)))
	var shadows: Array = PlayerArt.shadow_textures()
	check(shadows.size() == 3 and shadows[0] != null and shadows[1] != null and shadows[2] != null, "3 shadow textures load")
	if shadows.size() == 3 and shadows[0] != null:
		check(shadows[0].get_width() == 18 and shadows[0].get_height() == 6, "shadow_0 18x6")
		check(shadows[1].get_width() == 14 and shadows[1].get_height() ==5, "shadow_1 14x5")
		check(shadows[2].get_width() == 10 and shadows[2].get_height() == 4, "shadow_2 10x4")

	# ---- world props manifest ----
	var wm_text := FileAccess.get_file_as_string("res://assets/world/manifest.json")
	var wm = JSON.parse_string(wm_text)
	check(wm is Dictionary, "world manifest parses as JSON")
	if wm is Dictionary:
		check(wm.get("schema", "") == "pixel_water_sim.world_props/v1", "schema")
		check(wm["entries"].size() == 1215, "1215 entries")
		check(wm["biomes"].size() == 9 and wm["prop_kinds"].size() == 14, "9 biomes / 14 kinds")
		var dims := {}
		var all_exist := true
		for a in wm["atlases"]:
			if not FileAccess.file_exists("res://assets/world/" + str(a["sprite"])):
				all_exist = false
			dims[a["sprite"]] = [int(a["width"]), int(a["height"])]
		check(all_exist, "all 4 atlas PNGs exist in assets/world")
		var oob := 0
		var keys := {}
		var dup := 0
		for e in wm["entries"]:
			var d = dims[e["sprite"]]
			if int(e["rect"][0]) + int(e["rect"][2]) > d[0] or int(e["rect"][1]) + int(e["rect"][3]) > d[1]:
				oob += 1
			var key := "%d/%d/%d" % [int(e["biome"]), int(e["kind"]), int(e["variant"])]
			if keys.has(key):
				dup += 1
			keys[key] = true
		check(oob == 0, "all 1215 rects inside their atlas (%d out of bounds)" % oob)
		check(dup == 0, "biome/kind/variant keys unique")
		# decode one atlas PNG in Godot and sample the pixels of the first entry's rect
		var a0 = wm["entries"][0]
		var img := Image.new()
		var bytes := FileAccess.get_file_as_bytes("res://assets/world/" + str(a0["sprite"]))
		check(img.load_png_from_buffer(bytes) == OK, "flora atlas decodes in Godot")
		check(img.get_width() == int(wm["atlases"][0]["width"]) and img.get_height() == int(wm["atlases"][0]["height"]), "flora atlas dims match manifest")
		# count opaque pixels in the first entry's rect; must be > 0
		var opaque := 0
		for y in range(int(a0["rect"][1]), int(a0["rect"][1]) + int(a0["rect"][3])):
			for x in range(int(a0["rect"][0]), int(a0["rect"][0]) + int(a0["rect"][2])):
				if img.get_pixel(x, y).a > 0.0:
					opaque += 1
		check(opaque > 0, "first entry rect has opaque pixels (%d)" % opaque)
		print("first entry: %s/%s v%d rect=%s base_offset_y=%d footprints=%s" % [str(a0["biome_name"]), str(a0["kind_name"]), int(a0["variant"]), str(a0["rect"]), int(a0["base_offset_y"]), str(a0["footprints"])])

	print("RESULT failed=%d" % failed)
	quit(1 if failed > 0 else 0)
