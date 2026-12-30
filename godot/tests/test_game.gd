extends SceneTree
## Headless smoke test for the integrated game scene (scripts/water_scene.gd):
## sim core wiring, scene switching, toggles, HUD text, sky/world-fx updates, input handlers.
## Run: godot --headless --path godot --script tests/test_game.gd

var fails: int = 0
var game = null


func check(cond: bool, msg: String) -> void:
	if not cond:
		fails += 1
		print("FAIL: ", msg)


func _init() -> void:
	# Defer until the tree is running; instantiate the real game scene.
	run.call_deferred()


func run() -> void:
	game = load("res://scenes/water_test.tscn").instantiate()
	check(game != null, "game.tscn loads")
	if game == null:
		quit(1)
		return
	root.add_child(game)
	for i in 4:
		await process_frame
	check(game.core != null, "WaterCore instantiated")
	check(game.sky != null, "SkyState created")
	check(game.water_canvas != null, "WaterCanvas created")
	check(game.world_fx != null, "WorldFxLayer created")
	check(game.sky_layer != null and game.sky_layer.sky_viewport != null, "SkyLayer viewports created")
	check(game.hud != null, "HUD created")
	if game.core == null:
		quit(1)
		return

	# Initial scene: Beach.
	check(int(game.core.scene_kind()) == 2, "starts on Beach")
	var text: String = game.hud.get_text()
	check(text.begins_with("Sunlit Cove Beach  |  1/2/3/4/5/6 Scene"), "HUD scene name: %s" % text.left(40))
	check("480x270 @" in text, "HUD scale suffix")
	check("C(ON) B(ON) T(ON)" in text, "HUD toggle flags default ON")

	# Textures: 480x270/240x135 images, and sim advanced with ticks.
	var before: float = game.core.elapsed()
	for i in 3:
		await physics_frame
	check(game.core.elapsed() > before, "physics frames tick the sim")
	var sim_bytes: PackedByteArray = game.core.pack_sim()
	check(sim_bytes.size() == 240 * 135 * 4, "pack_sim size")

	# Toggles via key handler.
	game._handle_key(KEY_C)
	check(not game.water_canvas.caustics_enabled, "C toggles caustics")
	check("C(OFF)" in game.hud.get_text(), "HUD reflects caustics OFF")
	game._handle_key(KEY_B)
	check(not game.water_canvas.bayer_dither_enabled, "B toggles bayer")
	game._handle_key(KEY_T)
	check(not game.water_canvas.ambient_enabled, "T toggles ambient")
	game._handle_key(KEY_F)
	check(not game.world_fx.enabled, "F toggles world FX")
	check(not game.world_fx.surface_rect.visible, "FX surface hidden when F off")
	check("F(FX OFF)" in game.hud.get_text(), "HUD reflects FX OFF")
	game._handle_key(KEY_F)
	check(game.world_fx.enabled and game.world_fx.surface_rect.visible, "F toggles FX back on")
	game._handle_key(KEY_C)
	game._handle_key(KEY_B)
	game._handle_key(KEY_T)

	# Day/night controls.
	game.sky.auto_cycle = true
	game.sky.time_of_day = 0.5
	game._handle_key(KEY_P)
	check(not game.sky.auto_cycle, "P pauses cycle")
	game._handle_key(KEY_BRACKETRIGHT)
	check(game.sky.time_of_day > 0.5, "] scrubs forward")
	game._handle_key(KEY_BRACKETLEFT)
	check(absf(game.sky.time_of_day - 0.5) < 1e-4, "[ scrubs back")
	game._handle_key(KEY_BACKSLASH)
	check(absf(game.sky.time_of_day - 0.5) < 1e-4, "\\ resets noon")
	game._handle_key(KEY_P)
	check(game.sky.auto_cycle, "P resumes cycle")

	# Wave reset + pointer input do not error.
	game.core.inject_disturbance_view(240.0, 180.0, 3.8, -2.6)
	game._handle_key(KEY_R)

	# Scene switching (number keys, Tab cycle).
	game._handle_key(KEY_1)
	check(int(game.core.scene_kind()) == 0, "key 1 -> Cenote")
	check(game.hud.get_text().begins_with("Emerald Cenote  |"), "HUD updates after switch")
	game._handle_key(KEY_TAB)
	check(int(game.core.scene_kind()) == 1, "Tab cycles Cenote -> River")
	game._handle_key(KEY_TAB)
	check(int(game.core.scene_kind()) == 2, "Tab cycles River -> Beach")
	game._handle_key(KEY_6)
	check(int(game.core.scene_kind()) == 5, "key 6 -> Ocean")
	check(game.hud.get_text().begins_with("Open Ocean  |"), "HUD Ocean name")
	game._handle_key(KEY_TAB)
	check(int(game.core.scene_kind()) == 0, "Tab from Ocean -> Cenote")
	game._handle_key(KEY_3)
	check(int(game.core.scene_kind()) == 2, "key 3 -> Beach")

	# HUD toggle.
	game._handle_key(KEY_H)
	check(not game.hud.is_hud_visible(), "H toggles HUD off")
	game._handle_key(KEY_H)
	check(game.hud.is_hud_visible(), "H toggles HUD on")

	# Sim runs a full frame chain after switching.
	for i in 2:
		await process_frame

	if fails == 0:
		print("GAME SMOKE TEST PASS")
	else:
		print("GAME SMOKE TEST FAIL: %d" % fails)
	quit(1 if fails > 0 else 0)
