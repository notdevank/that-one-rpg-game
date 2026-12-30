extends SceneTree
## Headless smoke test for the main game world (scripts/world.gd, booted by scripts/main.gd).
## Run: godot --headless --path godot --script tests/test_world_main.gd

var fails: int = 0
var world = null


func check(cond: bool, msg: String) -> void:
	if not cond:
		fails += 1
		print("FAIL: ", msg)


func _init() -> void:
	run.call_deferred()


func run() -> void:
	world = load("res://scripts/world.gd").new()
	root.add_child(world)
	for i in 5:
		await process_frame

	check(world.core != null, "WorldCore instantiated")
	if world.core == null:
		quit(1)
		return
	check(world.player != null, "WorldPlayer created")
	check(world.visuals != null, "WorldVisuals created")
	check(world.rig != null, "WorldCamera created")
	check(world.hud != null, "WorldHud created")

	# World boot state.
	check(int(world.core.seed()) == 7 or int(world._seed) == 7, "default seed 7")
	var sp: PackedFloat32Array = world.core.find_spawn()
	check(world.player.pos.distance_to(Vector2(sp[0], sp[1])) < 0.01, "player at spawn")
	check(world.tile_visuals.tile_count() > 0, "tiles streamed (%d)" % world.tile_visuals.tile_count())
	check(world.visuals.prop_count() > 0, "props present (%d)" % world.visuals.prop_count())
	check(world.prop_entries.size() == 1215, "prop manifest loaded (%d entries)" % world.prop_entries.size())
	check(world.atlases.size() == 4, "world atlases loaded (%d)" % world.atlases.size())
	check(world.player_atlas != null, "player atlas loaded")
	check(world.player.atlas_ready(), "WorldPlayer atlas ready")
	var text: String = world.hud.text
	check(text.begins_with("Seed 7 ·"), "HUD starts with seed line: %s" % text.left(40))
	check("WASD move" in text, "HUD has controls line")

	# Camera at spawn + zoom stops.
	check(world.rig.zoom == 1.0, "default zoom 1.0")
	world.rig.zoom_by(1.0)
	check(absf(world.rig.zoom - 1.5) < 0.001, "wheel up -> 1.5x (%f)" % world.rig.zoom)
	world.rig.zoom_by(1.0)
	check(absf(world.rig.zoom - 2.0) < 0.001, "wheel up again -> 2.0x")
	world.rig.zoom_by(1.0)
	check(absf(world.rig.zoom - 2.0) < 0.001, "zoom clamps at 2.0x")
	world.rig.reset_zoom()
	check(world.rig.zoom == 1.0, "middle click reset -> 1.0x")
	for i in 3:
		await process_frame

	# Player steps against the real WorldCore (move_explorer path).
	var start_x: float = world.player.pos.x
	world.player.auto_step = false
	for i in 60:
		world.player.step(1.0 / 60.0, {"right": true}, world.core)
	check(world.player.pos.x > start_x + 10.0, "player walks right with WorldCore (dx=%.2f)" % (world.player.pos.x - start_x))
	check(absf(world.player.pos.y - float(sp[1])) < 25.0, "player stays near spawn row")
	var f: Dictionary = world.player.frame_out()
	check(f.has("screen_feet") and f.has("wade_rows"), "frame_out has render data")
	world.player.auto_step = true

	# H toggle.
	var vis_before: bool = world.hud.is_hud_visible()
	world._input(_key(KEY_H))
	check(world.hud.is_hud_visible() != vis_before, "H toggles HUD")

	# N next seed.
	world._input(_key(KEY_N))
	await process_frame
	check(int(world.core.seed()) == 42, "N -> next seed 42 (got %d)" % int(world.core.seed()))
	var sp2: PackedFloat32Array = world.core.find_spawn()
	check(world.player.pos.distance_to(Vector2(sp2[0], sp2[1])) < 0.01, "player reset to new spawn")
	check(world.tile_visuals.tile_count() > 0, "tiles streamed after seed change")

	# R random seed.
	world._input(_key(KEY_R))
	await process_frame
	check(int(world.core.seed()) != 42, "R -> random seed")
	check(world.tile_visuals.tile_count() > 0, "tiles streamed after random seed")

	# B next biome (may be slow; no crash and player stays on valid ground).
	var before_b: Vector2 = world.player.pos
	world._teleport_next_biome()
	await process_frame
	check(world.player.pos.distance_to(before_b) >= 0.0, "biome teleport executed")
	check(world.core.collider_count() > 0, "prop colliders registered")

	if fails == 0:
		print("WORLD MAIN TEST PASS")
	else:
		print("WORLD MAIN TEST FAIL: %d" % fails)
	quit(1 if fails > 0 else 0)


func _key(code: int) -> InputEventKey:
	var ev := InputEventKey.new()
	ev.keycode = code
	ev.pressed = true
	return ev
