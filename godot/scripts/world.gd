extends Node2D
## Main game world — infinite smooth-terrain RPG world (Godot 4.8 port of the Bevy
## `--bin terrain` showcase, src/smooth_terrain/runtime.rs).
##
## Architecture (mirrors the Bevy runtime):
##   WorldCore (Rust GDExtension, terrain_smooth crate) -> baked 256×256 terrain tiles,
##   prop spawn lists, height/biome/water queries and the exact explorer movement;
##   WorldVisuals -> screen-space drawing (tiles, then props + player y-sorted with Bevy's
##   sort keys); WorldCamera -> terrain-aware follow + zoom; WorldPlayer -> 8-dir explorer
##   state machine/locomotion/swim; WorldHud -> multi-line status panel.
## CLI: --seed N  --no-hud  --capture out.png [--warmup N]

const Capture := preload("res://scripts/capture.gd")
const PlayerArtScript := preload("res://scripts/player_art.gd")
const WorldVisualsScript := preload("res://scripts/world_visuals.gd")
const WorldTilesScript := preload("res://scripts/world_tiles.gd")
const WorldHudScript := preload("res://scripts/world_hud.gd")
const WorldCameraScript := preload("res://scripts/world_camera.gd")
const WorldPlayerScript := preload("res://scripts/world_player.gd")
const PostFx := preload("res://scripts/post_fx.gd")

const VIEW_W: int = 480
const VIEW_H: int = 270
const VIEW_CENTER := Vector2(240.0, 135.0)
const TILE_PX: int = 256
const PREFETCH_MARGIN_PX: float = 256.0
const KEEP_MARGIN_PX: float = 512.0
const LOADS_PER_FRAME: int = 2
const STREAM_BUDGET_MS: float = 12.0
const DEFAULT_SEED: int = 7
const SEEDS: Array[int] = [7, 42, 1337, 2025, 31, 9001, 123456, 5]

var core = null
var rig = null
var player = null
var light = null                   # WorldLightLayer (sky / relief / shadows / atmosphere)
var visuals = null
var tile_visuals = null
var hud = null
var tile_root: Node2D
var entity_root: Node2D

var manifest: Dictionary = {}
var prop_entries: Dictionary = {}   # "biome,kind,variant" -> manifest entry
var atlases: Dictionary = {}        # sprite filename -> Texture2D
var player_atlas: ImageTexture = null

var tiles: Dictionary = {}          # Vector2i -> true
var tile_relief: Dictionary = {}    # Vector2i -> PackedByteArray (256x256 rgba relief data)
var _args: Dictionary = {}
var _seed: int = DEFAULT_SEED
var _seed_index: int = 0
var _rng := RandomNumberGenerator.new()
var _hud_timer: float = 0.0
var _fps_smooth: float = 1.0 / 60.0
var _bake_ms_max: float = 0.0
var _bake_count: int = 0
var _capture_started: bool = false


func _ready() -> void:
	_args = Capture.parse_args(OS.get_cmdline_user_args())
	_parse_extra_args()

	core = ClassDB.instantiate("WorldCore")
	if core == null:
		push_error("WorldCore GDExtension class not found — run godot/rust_core/build.sh and `godot --headless --path godot --import`")
		return

	_load_assets()
	_build_layers()

	_seed = int(_args.get("seed", DEFAULT_SEED))
	_seed_index = SEEDS.find(_seed)
	_boot_seed(_seed)
	_setup_light_layer()

	get_window().title = "Infinite Terrain — WASD move · Shift sprint / fast swim · Space hop · N seed · R random world · B biome · H HUD"
	if String(_args.get("capture", "")) != "" and not _capture_started:
		_capture_started = true
		_run_capture.call_deferred()


func _setup_light_layer() -> void:
	# World lighting/relief/sky overlay stack (GDScript port of sky.rs/relief.rs/shader_fx.rs).
	if not ResourceLoader.exists("res://scripts/world_light_layer.gd"):
		return
	var script = load("res://scripts/world_light_layer.gd")
	if script == null:
		return
	light = script.new()
	if light == null:
		return
	light.name = "WorldLight"
	light.process_priority = -10
	add_child(light)
	if light.has_method("setup"):
		light.setup(self)
	if _args.has("time") and light.get("sky") != null:
		light.sky.time_of_day = float(_args["time"])
		light.sky.auto_cycle = false


func _parse_extra_args() -> void:
	var argv: PackedStringArray = OS.get_cmdline_user_args()
	var i: int = 0
	while i < argv.size():
		var a: String = argv[i]
		if a == "--seed" and i + 1 < argv.size():
			_args["seed"] = int(argv[i + 1]); i += 2
		elif a == "--no-hud":
			_args["no_hud"] = true; i += 1
		elif a == "--time" and i + 1 < argv.size():
			_args["time"] = float(argv[i + 1]); i += 2
		else:
			i += 1


func _load_assets() -> void:
	manifest = {}
	var parsed = JSON.parse_string(FileAccess.get_file_as_string("res://assets/world/manifest.json"))
	if parsed is Dictionary:
		manifest = parsed
	else:
		push_error("assets/world/manifest.json missing or invalid")
		return
	for e in manifest.get("entries", []):
		var key := "%d,%d,%d" % [int(e["biome"]), int(e["kind"]), int(e["variant"])]
		prop_entries[key] = e
	for a in manifest.get("atlases", []):
		var sprite_name := str(a["sprite"])
		var tex: Texture2D = load("res://assets/world/" + sprite_name)
		if tex != null:
			atlases[sprite_name] = tex
	var pman: Dictionary = PlayerArtScript.load_manifest()
	if not pman.is_empty():
		player_atlas = PlayerArtScript.atlas_texture(pman)


func _build_layers() -> void:
	# Layer 0 — baked terrain tiles (world-space under the camera transform).
	var tiles_layer := CanvasLayer.new()
	tiles_layer.name = "TilesLayer"
	tiles_layer.layer = 0
	add_child(tiles_layer)
	tile_root = Node2D.new()
	tile_root.name = "TileRoot"
	tiles_layer.add_child(tile_root)
	tile_visuals = WorldTilesScript.new()
	tile_visuals.name = "WorldTiles"
	tile_root.add_child(tile_visuals)

	# Layer 6 — props + player (world-space under the same camera transform; the gap
	# leaves room for the water/relief/shadow-composite overlay layers 1..5).
	var entity_layer := CanvasLayer.new()
	entity_layer.name = "EntityLayer"
	entity_layer.layer = 6
	add_child(entity_layer)
	entity_root = Node2D.new()
	entity_root.name = "EntityRoot"
	entity_layer.add_child(entity_root)

	visuals = WorldVisualsScript.new()
	visuals.name = "WorldVisuals"
	entity_root.add_child(visuals)
	visuals.player_atlas = player_atlas

	player = WorldPlayerScript.new()
	player.name = "WorldPlayer"
	entity_root.add_child(player)
	player.setup(core)
	player.auto_step = true
	player.visible = false  # drawn by WorldVisuals so it interleaves with props
	visuals.player = player

	hud = WorldHudScript.new()
	hud.name = "WorldHud"
	add_child(hud)
	if bool(_args.get("no_hud", false)):
		hud.toggle_visible()

	rig = WorldCameraScript.new(Vector2.ZERO)

	# Post-process (Bevy smooth-terrain camera): HDR + Khronos PBR Neutral + DebandDither +
	# Bloom "Cozy" preset (bloom_for_mode(1), src/smooth_terrain/shader_fx.rs:611-622).
	var post_layer := CanvasLayer.new()
	post_layer.name = "PostFX"
	post_layer.layer = 70
	add_child(post_layer)
	var post_rect := ColorRect.new()
	post_rect.name = "PostRect"
	post_rect.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	post_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	var mat := ShaderMaterial.new()
	mat.shader = load("res://shaders/post_process.gdshader")
	mat.set_shader_parameter("tonemap_enabled", true)
	mat.set_shader_parameter("exposure", 1.0)
	mat.set_shader_parameter("bloom_mode", 0)
	mat.set_shader_parameter("bloom_intensity", 0.05)
	mat.set_shader_parameter("bloom_threshold", 1.0)
	mat.set_shader_parameter("bloom_threshold_softness", 0.15)
	mat.set_shader_parameter("bloom_low_frequency_boost", 0.35)
	mat.set_shader_parameter("bloom_low_frequency_boost_curvature", 0.90)
	mat.set_shader_parameter("bloom_high_pass_frequency", 0.80)
	mat.set_shader_parameter("bloom_max_mip", 5.0)
	mat.set_shader_parameter("bloom_lods", 5)
	post_rect.material = mat
	post_layer.add_child(post_rect)


func _boot_seed(new_seed: int) -> void:
	_seed = new_seed
	_seed_index = SEEDS.find(_seed)
	core.start(new_seed)
	var spawn_arr: PackedFloat32Array = core.find_spawn()
	var spawn := Vector2(spawn_arr[0], spawn_arr[1])
	player.reset(spawn)
	rig = WorldCameraScript.new(player.camera_target(core))
	rig.snap_to(player.camera_target(core))
	rig.apply_to(tile_root, VIEW_CENTER)
	rig.apply_to(entity_root, VIEW_CENTER)
	player.sync_visuals(rig.snapped)
	_clear_tiles()
	_stream_tiles(true)
	visuals.queue_redraw()
	_update_hud(true)


## Relief bytes (256×256 RGBA: elevation px, gloss, kind, elevated) of a loaded tile.
func get_tile_relief(key: Vector2i) -> PackedByteArray:
	return tile_relief.get(key, PackedByteArray())


func _clear_tiles() -> void:
	tiles.clear()
	tile_relief.clear()
	tile_visuals.clear()
	visuals.clear()
	if core != null:
		core.clear_colliders()


func _view_half_extents(zoom: float) -> Vector2:
	var z: float = clampf(zoom, 0.5, 2.0)
	var aspect: float = float(VIEW_W) / float(VIEW_H)
	return Vector2((float(VIEW_H) * 0.5) * maxf(aspect, 1.0) / z, (float(VIEW_H) * 0.5) / z)


func _tile_range(focus: Vector2, half_w: float, half_h: float, margin: float) -> Array[int]:
	var s: float = float(TILE_PX)
	return [
		int(floor((focus.x - half_w - margin) / s)),
		int(floor((focus.x + half_w + margin) / s)),
		int(floor((focus.y - half_h - margin) / s)),
		int(floor((focus.y + half_h + margin) / s)),
	]


func _prop_item(p: Dictionary) -> Dictionary:
	var key := "%d,%d,%d" % [int(p["biome"]), int(p["kind"]), int(p["variant"])]
	if not prop_entries.has(key):
		return {}
	var e: Dictionary = prop_entries[key]
	var sprite_name := str(e["sprite"])
	if not atlases.has(sprite_name):
		return {}
	var rect: Array = e["rect"]
	var src := Rect2(float(rect[0]), float(rect[1]), float(rect[2]), float(rect[3]))
	var w: float = float(e["width"])
	var h: float = float(e["height"])
	var bo: float = float(e["base_offset_y"])
	var base_x: float = round(float(p["x"]))
	var base_y: float = round(float(p["screen_y"]))
	var dst := Rect2(base_x - w * 0.5, base_y - (h - bo), w, h)
	# Bevy sort depth: y + ground_z = 2y - screen_y (see runtime.rs PropSortY).
	var sort_depth: float = float(p["y"]) + (float(p["y"]) - float(p["screen_y"]))
	return {"key": sort_depth, "tex": atlases[sprite_name], "src": src, "dst": dst}


func _prop_colliders(p: Dictionary) -> Array:
	# Solid prop footprints (manifest [dx, dy, rx, ry] sprite-local offsets from the base point).
	var key := "%d,%d,%d" % [int(p["biome"]), int(p["kind"]), int(p["variant"])]
	if not prop_entries.has(key):
		return []
	var fps: Array = (prop_entries[key] as Dictionary).get("footprints", [])
	if fps.is_empty():
		return []
	var out: Array = []
	var bx: float = float(p["x"])
	var by: float = float(p["y"])
	for f in fps:
		out.append([bx + float(f[0]), by + float(f[1]), float(f[2]), float(f[3])])
	return out


func _load_tile(tx: int, ty: int) -> bool:
	var key := Vector2i(tx, ty)
	if tiles.has(key):
		return false
	var t0: int = Time.get_ticks_usec()
	var data: Dictionary = core.bake_tile(tx, ty)
	var elapsed_ms: float = float(Time.get_ticks_usec() - t0) / 1000.0
	_bake_count += 1
	if elapsed_ms > _bake_ms_max:
		_bake_ms_max = elapsed_ms
	var pixels: PackedByteArray = data["pixels"]
	var img := Image.create_from_data(TILE_PX, TILE_PX, false, Image.FORMAT_RGBA8, pixels)
	var tex := ImageTexture.create_from_image(img)
	var items: Array = []
	var colliders: Array = []
	for p in data["props"]:
		var item: Dictionary = _prop_item(p)
		if not item.is_empty():
			items.append(item)
		colliders.append_array(_prop_colliders(p))
	tiles[key] = true
	tile_relief[key] = data["relief"]
	tile_visuals.set_tile(key, tex)
	visuals.set_props(key, items)
	core.set_tile_colliders(tx, ty, colliders)
	return true


func _stream_tiles(settle: bool = false) -> void:
	if core == null or rig == null:
		return
	var focus: Vector2 = rig.snapped
	var zoom: float = rig.smoothed_zoom
	var half: Vector2 = _view_half_extents(zoom)

	# Hysteresis: unload tiles further than KEEP_MARGIN_PX outside the view.
	var keep: Array[int] = _tile_range(focus, half.x, half.y, KEEP_MARGIN_PX)
	var stale: Array = []
	for key in tiles:
		if key.x < keep[0] or key.x > keep[1] or key.y < keep[2] or key.y > keep[3]:
			stale.append(key)
	for key in stale:
		tiles.erase(key)
		tile_relief.erase(key)
		tile_visuals.remove_tile(key)
		visuals.remove_props(key)
		core.clear_tile_colliders(key.x, key.y)

	# Bake missing tiles in view + prefetch margin, nearest first.
	var rng: Array[int] = _tile_range(focus, half.x, half.y, PREFETCH_MARGIN_PX)
	var missing: Array = []
	for ty in range(rng[2], rng[3] + 1):
		for tx in range(rng[0], rng[1] + 1):
			if tiles.has(Vector2i(tx, ty)):
				continue
			var dx: float = float(tx) * float(TILE_PX) + 128.0 - focus.x
			var dy: float = float(ty) * float(TILE_PX) + 128.0 - focus.y
			missing.append([dx * dx + dy * dy, tx, ty])
	missing.sort_custom(func(a, b): return float(a[0]) < float(b[0]))
	var start: int = Time.get_ticks_usec()
	var loaded: int = 0
	for m in missing:
		if not settle:
			if loaded >= LOADS_PER_FRAME:
				break
			if loaded > 0 and float(Time.get_ticks_usec() - start) / 1000.0 >= STREAM_BUDGET_MS:
				break
		if _load_tile(int(m[1]), int(m[2])):
			loaded += 1
		if settle and loaded >= 64:
			break


func _process(delta: float) -> void:
	if core == null or rig == null:
		return
	var dt: float = minf(delta, 0.1)
	_fps_smooth += (delta - _fps_smooth) * 0.08

	# Camera follow (terrain-aware: uses the player's rendered ground pose target).
	var target: Vector2 = player.camera_target(core)
	rig.step_follow(dt, target)
	rig.apply_to(tile_root, VIEW_CENTER)
	rig.apply_to(entity_root, VIEW_CENTER)
	player.sync_visuals(rig.snapped)

	# Tile streaming + redraw.
	_stream_tiles()
	visuals.queue_redraw()

	_hud_timer += delta
	if _hud_timer >= 0.12:
		_hud_timer = 0.0
		_update_hud()


func _update_hud(force: bool = false) -> void:
	if hud == null or core == null or player == null:
		return
	var p: Vector2 = player.pos
	var z: float = float(core.height_at(p.x, p.y))
	var sy: float = float(core.screen_y_at(p.x, p.y))
	var tile := Vector2i(int(floor(p.x / float(TILE_PX))), int(floor(sy / float(TILE_PX))))
	var water := "dry"
	if player.swimming:
		water = "swimming (%.2f)" % player.water_depth
	elif player.wading:
		water = "%s (%.2f)" % [WorldPlayerScript.posture_name(player.posture), player.water_depth]
	elif WorldPlayerScript.is_in_water(player.posture):
		water = "%s · airborne" % WorldPlayerScript.posture_name(player.posture)
	var biome_name: String = str(core.terrain_seed_biome_name(int(core.biome_at(p.x, p.y))))
	var fps: int = int(round(1.0 / maxf(_fps_smooth, 1.0 / 240.0)))
	var state := {
		"seed": _seed,
		"tile": tile,
		"biome": biome_name,
		"z": z,
		"tier": int(core.tier_at(p.x, p.y)),
		"water": water,
		"zoom": rig.zoom,
		"tiles": tiles.size(),
		"fps": fps,
		"ground": "G1 grass",
		"time": "12:00",
		"cycle": false,
	}
	if light != null and light.has_method("clock_label"):
		state["time"] = light.clock_label()
		state["cycle"] = light.cycle_on()
		if light.get("fx") != null and light.fx.has_method("hud_summary"):
			state["line4"] = light.fx.hud_summary()
	hud.update_state(state)


func _input(event: InputEvent) -> void:
	if core == null or rig == null:
		return
	if event is InputEventMouseButton:
		var mb: InputEventMouseButton = event
		if mb.button_index == MOUSE_BUTTON_WHEEL_UP and mb.pressed:
			rig.zoom_by(1.0)
		elif mb.button_index == MOUSE_BUTTON_WHEEL_DOWN and mb.pressed:
			rig.zoom_by(-1.0)
		elif mb.button_index == MOUSE_BUTTON_MIDDLE and mb.pressed:
			rig.reset_zoom()
	elif event is InputEventKey and event.pressed and not event.echo:
		match (event as InputEventKey).keycode:
			KEY_H:
				if hud != null:
					hud.toggle_visible()
			KEY_N:
				var next_index: int = (_seed_index + 1) % SEEDS.size() if _seed_index >= 0 else 0
				_boot_seed(SEEDS[next_index])
			KEY_R:
				_rng.seed = Time.get_ticks_usec()
				_boot_seed(_rng.randi() % 1000000 + 1)
			KEY_B:
				_teleport_next_biome()


func _teleport_next_biome() -> void:
	var p: Vector2 = player.pos
	var next_biome: int = (int(core.biome_at(p.x, p.y)) + 1) % 9
	var tx: int = int(floor(p.x / float(TILE_PX)))
	var ty: int = int(floor(float(core.screen_y_at(p.x, p.y)) / float(TILE_PX)))
	var res: Dictionary = core.find_biome_sample(next_biome, tx, ty, 1500)
	if not bool(res.get("found", false)):
		return
	player.reset(Vector2(float(res["x"]), float(res["y"])))
	rig.snap_to(player.camera_target(core))
	rig.apply_to(tile_root, VIEW_CENTER)
	rig.apply_to(entity_root, VIEW_CENTER)
	player.sync_visuals(rig.snapped)
	_clear_tiles()
	_stream_tiles(true)
	_update_hud(true)


func _settle_tiles() -> void:
	# Bake everything visible synchronously (capture/test determinism).
	_stream_tiles(true)
	_stream_tiles(true)


func _run_capture() -> void:
	for i in maxi(1, int(_args.get("warmup", 4))):
		await get_tree().process_frame
	_settle_tiles()
	rig.apply_to(tile_root, VIEW_CENTER)
	rig.apply_to(entity_root, VIEW_CENTER)
	player.sync_visuals(rig.snapped)
	visuals.queue_redraw()
	_update_hud(true)
	await get_tree().process_frame
	await RenderingServer.frame_post_draw
	var img := Capture.grab(get_viewport())
	var encode_srgb: bool = not bool(_args.get("capture_linear", false))
	var gain: float = float(_args.get("capture_gain", 1.0))
	print("[world capture] %s | seed=%d tiles=%d props=%d bake_max=%.2fms" % [
		Capture.describe_image(img), _seed, tile_visuals.tile_count(), visuals.prop_count(), _bake_ms_max])
	var path: String = String(_args.get("capture", ""))
	var err := Capture.save_png(img, path, gain, encode_srgb)
	print("[world capture] saved %s (err=%d)" % [path, err])
	get_tree().quit(0 if err == OK else 1)
