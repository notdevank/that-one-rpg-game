extends Node
## Emerald Cenote Lagoon — fixed water-scene test bed (direct port of the Bevy water scenes).
## Development/test scene: the main game boots the smooth-terrain world (`world.gd`); this
## host keeps the six fixed 480x270 water scenes available (dev flag `--water-scene`).
##
## Mirrors src/app.rs + src/water.rs setup/sync + src/sky_pass.rs + src/world_fx.rs:
##   root viewport 480x270 (stretch viewport + integer + keep, HDR 2D on)
##   CanvasLayer 0   water canvas (water_pixel.gdshader + Rust WaterCore textures)
##   CanvasLayer 1   world-FX surface pass (AO / wet reflections / form shading)
##   CanvasLayer 2   fish canvas, CanvasLayer 3 critters (later phases)
##   CanvasLayer 4   player (contact shadow + procedural sprite)
##   CanvasLayer 5   world-FX shadow pass (shadow mask + cloud shadows + haze)
##   CanvasLayer 6   night tint overlay
##   CanvasLayer 70  post-process (bloom + Khronos PBR Neutral tonemap)
##   CanvasLayer 100 HUD (never bloomed/tonemapped)
##
## CLI (after `--`): --scene N  --time T  --ticks N  --capture PATH [--warmup N]
## plus scripts/capture.gd flags (--diag, --post, --bloom-*, --capture-linear, --capture-gain).

const WaterCanvasScript := preload("res://scripts/water_canvas.gd")
const SkyLayerScript := preload("res://scripts/sky_layer.gd")
const WorldFxLayerScript := preload("res://scripts/world_fx_layer.gd")
const SkyStateScript := preload("res://scripts/sky_state.gd")
const ScaleController := preload("res://scripts/scale_controller.gd")
const Capture := preload("res://scripts/capture.gd")
const PostFx := preload("res://scripts/post_fx.gd")
const HudScript := preload("res://scripts/hud.gd")

const VIEW_W: int = 480
const VIEW_H: int = 270
const Y_SCALE: float = 0.64
const DEFAULT_SCENE: int = 2  # Beach
const SCENE_IDS: Array[String] = ["cenote", "river", "beach", "pond", "swamp", "ocean"]
const SCENE_TITLES: Array[String] = [
	"Emerald Cenote Lagoon — Emerald Cenote",
	"Emerald Cenote Lagoon — Emerald Gorge River",
	"Emerald Cenote Lagoon — Sunlit Cove Beach",
	"Emerald Cenote Lagoon — Stillwater Pond",
	"Emerald Cenote Lagoon — Gloamfen Swamp",
	"Emerald Cenote Lagoon — Open Ocean",
]
# Bevy pointer constants (src/water.rs:66-71)
const CLICK_SPLASH_RADIUS: float = 3.8
const CLICK_SPLASH_STRENGTH: float = -2.6
const HEAVY_SPLASH_RADIUS: float = 6.2
const HEAVY_SPLASH_STRENGTH: float = -4.6
const DRAG_WAKE_RADIUS: float = 2.6
const DRAG_WAKE_STRENGTH: float = -0.98

var core = null            # WaterCore (GDExtension)
var sky = null             # SkyState
var water_canvas = null    # WaterCanvas
var sky_layer = null       # SkyLayer
var world_fx = null        # WorldFxLayer
var hud = null             # GameHud
var player = null          # Player (if scripts/player.gd available)
var _material_post: ShaderMaterial
var _night_rect: ColorRect
var _night_material: ShaderMaterial
var _args: Dictionary = {}
var _drag_cell: Vector2i = Vector2i(-9999, -9999)
var _drag_active: bool = false
var _pending_ticks: int = 0


func _ready() -> void:
	_args = Capture.parse_args(OS.get_cmdline_user_args())
	_parse_extra_args()

	core = ClassDB.instantiate("WaterCore")
	if core == null:
		push_error("WaterCore GDExtension class not found — run rust_core/build.sh and `godot --headless --path godot --import`")
		return
	sky = SkyStateScript.new()
	var start_scene: int = int(_args.get("scene", DEFAULT_SCENE))
	core.start(clampi(start_scene, 0, 5))
	if _args.has("time"):
		sky.time_of_day = float(_args["time"])
		sky.auto_cycle = false

	_build_layers()
	water_canvas.bind_core(core)
	if bool(_args.get("no_fx", false)):
		world_fx.enabled = false
		world_fx.apply_visibility()
	if bool(_args.get("no_hud", false)) and hud != null:
		hud.visible = false
	_setup_player()
	if _args.has("ticks"):
		_pending_ticks = int(_args["ticks"])

	_update_all(0.0)
	if String(_args.get("capture", "")) != "":
		_run_capture.call_deferred()
	elif bool(_args.get("diag", false)):
		_print_diagnostics.call_deferred()


func _parse_extra_args() -> void:
	var argv: PackedStringArray = OS.get_cmdline_user_args()
	var i: int = 0
	if not _args.has("scene"):
		_args["scene"] = DEFAULT_SCENE
	while i < argv.size():
		var a: String = argv[i]
		if a == "--scene" and i + 1 < argv.size():
			_args["scene"] = int(argv[i + 1]); i += 2
		elif a == "--time" and i + 1 < argv.size():
			_args["time"] = float(argv[i + 1]); i += 2
		elif a == "--ticks" and i + 1 < argv.size():
			_args["ticks"] = int(argv[i + 1]); i += 2
		elif a == "--no-fx":
			_args["no_fx"] = true; i += 1
		elif a == "--no-hud":
			_args["no_hud"] = true; i += 1
		else:
			i += 1


func _build_layers() -> void:
	# Layer 0 — water canvas.
	var world_layer := CanvasLayer.new()
	world_layer.name = "WaterLayer"
	world_layer.layer = 0
	add_child(world_layer)
	water_canvas = WaterCanvasScript.new()
	water_canvas.name = "WaterCanvas"
	world_layer.add_child(water_canvas)
	water_canvas.bind_core(core)  # idempotent; ensures material exists early

	# Sky + cloud-shadow offscreen passes.
	sky_layer = SkyLayerScript.new()
	sky_layer.name = "SkyLayer"
	add_child(sky_layer)

	# World FX: surface pass below sprites (layer 1), shadow pass above sprites (layer 5).
	world_fx = WorldFxLayerScript.new()
	world_fx.name = "WorldFx"
	add_child(world_fx)
	var fx_surface_layer := CanvasLayer.new()
	fx_surface_layer.name = "WorldFxSurfaceLayer"
	fx_surface_layer.layer = 1
	add_child(fx_surface_layer)
	fx_surface_layer.add_child(world_fx.surface_rect)
	var fx_shadow_layer := CanvasLayer.new()
	fx_shadow_layer.name = "WorldFxShadowLayer"
	fx_shadow_layer.layer = 5
	add_child(fx_shadow_layer)
	fx_shadow_layer.add_child(world_fx.shadow_rect)

	# Layer 6 — night tint.
	var night_layer := CanvasLayer.new()
	night_layer.name = "NightTintLayer"
	night_layer.layer = 6
	add_child(night_layer)
	_night_rect = ColorRect.new()
	_night_rect.name = "NightTint"
	_night_rect.position = Vector2.ZERO
	_night_rect.size = Vector2(VIEW_W, VIEW_H)
	_night_rect.color = Color.WHITE
	_night_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_night_material = ShaderMaterial.new()
	_night_material.shader = load("res://shaders/night_tint.gdshader")
	_night_rect.material = _night_material
	night_layer.add_child(_night_rect)

	# Layer 70 — post-process (bloom + Khronos PBR Neutral tonemap).
	var post_layer := CanvasLayer.new()
	post_layer.name = "PostFX"
	post_layer.layer = 70
	add_child(post_layer)
	var post_rect := ColorRect.new()
	post_rect.name = "PostRect"
	post_rect.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	post_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_material_post = ShaderMaterial.new()
	_material_post.shader = load("res://shaders/post_process.gdshader")
	post_rect.material = _material_post
	post_layer.add_child(post_rect)
	_apply_post_args()

	# Layer 100 — HUD.
	hud = HudScript.new()
	hud.name = "Hud"
	add_child(hud)


func _apply_post_args() -> void:
	var mode: String = String(_args.get("post", ""))
	if mode != "":
		PostFx.apply_mode(_material_post, mode)
	match String(_args.get("bloom_mode", "")):
		"taps":
			_material_post.set_shader_parameter("bloom_mode", 0)
		"mips":
			_material_post.set_shader_parameter("bloom_mode", 1)
	if float(_args.get("bloom_intensity", -1.0)) >= 0.0:
		_material_post.set_shader_parameter("bloom_intensity", float(_args["bloom_intensity"]))
	if float(_args.get("threshold", -1.0)) >= 0.0:
		_material_post.set_shader_parameter("bloom_threshold", float(_args["threshold"]))


func _setup_player() -> void:
	# scripts/player.gd is delivered by the player port; load it when present.
	if not ResourceLoader.exists("res://scripts/player.gd"):
		return
	var script = load("res://scripts/player.gd")
	if script == null:
		return
	var p = script.new()
	if p == null:
		return
	var layer := CanvasLayer.new()
	layer.name = "PlayerLayer"
	layer.layer = 4
	add_child(layer)
	layer.add_child(p)
	player = p
	if player.has_method("bind_core"):
		player.bind_core(core)
	if "auto_step" in player:
		player.auto_step = true
	if player.has_method("reset"):
		player.reset(_scene_player_start(int(core.scene_kind())))


func _scene_player_start(kind: int) -> Vector2:
	match kind:
		0: return Vector2(72.0, 162.0)     # Cenote
		1: return Vector2(112.0, 224.0)    # River
		2: return Vector2(216.0, 82.0)     # Beach
		3: return Vector2(240.0, 236.0)    # Pond
		4: return Vector2(240.0, 246.0)    # Swamp
		_: return Vector2(240.0, 208.0)    # Ocean


func _physics_process(delta: float) -> void:
	if core == null:
		return
	if _pending_ticks > 0:
		for i in _pending_ticks:
			core.tick(1.0 / 60.0)
		_pending_ticks = 0
		return
	core.tick(delta)


func _process(delta: float) -> void:
	if core == null:
		return
	sky.advance(delta)
	_update_all(delta)


func _update_all(delta: float) -> void:
	var elapsed: float = core.elapsed()
	# 1) Sky + cloud-shadow passes.
	sky_layer.update(sky, elapsed, Y_SCALE)

	# 2) Water canvas: pack sim/flow textures + push shader uniforms.
	_push_player_uniforms()
	water_canvas.update_frame(core, sky, world_fx.enabled)

	# 3) World FX surface + shadow passes + offscreen mask.
	var player_info := Vector4.ZERO
	if player != null and player.has_method("shadow_info"):
		player_info = player.shadow_info()
	world_fx.apply_visibility()
	world_fx.update(
		sky, elapsed, Y_SCALE, int(core.scene_kind()), player_info,
		water_canvas.get_world_texture(),
		sky_layer.get_sky_texture(),
		sky_layer.get_cloud_shadow_texture(),
	)

	# 4) Night tint.
	_night_material.set_shader_parameter("u_mood", Vector4(
		sky.night_factor(), sky.twilight_factor(), 0.0, 0.0))

	# 5) HUD (player visuals are uploaded by its own step()).
	_update_hud()


func _push_player_uniforms() -> void:
	if player != null and player.has_method("char_uniforms"):
		var cu: Dictionary = player.char_uniforms()
		water_canvas.set_char(cu.get("char_info", Vector4.ZERO), cu.get("char_anim", Vector4.ZERO))
	else:
		water_canvas.set_char(Vector4.ZERO, Vector4.ZERO)


func _update_hud() -> void:
	if hud == null or core == null:
		return
	var scene_id: String = SCENE_IDS[clampi(int(core.scene_kind()), 0, 5)]
	hud.update_state({
		"scene_name": HudScript.scene_display_name(scene_id),
		"caustics": water_canvas.caustics_enabled,
		"bayer": water_canvas.bayer_dither_enabled,
		"ambient": water_canvas.ambient_enabled,
		"world_fx": world_fx.enabled,
		"cycle": sky.auto_cycle,
		"clock_label": sky.clock_label(),
		"scale": ScaleController.current_scale(get_window()),
	})


func _switch_scene(kind: int) -> void:
	if core == null:
		return
	core.switch_scene(kind)
	water_canvas.bind_core(core)
	if player != null and player.has_method("reset"):
		player.reset(_scene_player_start(kind))
	get_window().title = SCENE_TITLES[clampi(kind, 0, 5)]
	_update_all(0.0)


func _unhandled_input(event: InputEvent) -> void:
	if core == null:
		return
	if event is InputEventKey and event.pressed and not event.echo:
		_handle_key(event.keycode)
	elif event is InputEventMouseButton:
		_handle_mouse_button(event)
	elif event is InputEventMouseMotion:
		_handle_mouse_motion(event)


func _handle_key(key: int) -> void:
	match key:
		KEY_1: _switch_scene(0)
		KEY_2: _switch_scene(1)
		KEY_3: _switch_scene(2)
		KEY_4: _switch_scene(3)
		KEY_5: _switch_scene(4)
		KEY_6: _switch_scene(5)
		KEY_TAB:
			var id: String = SCENE_IDS[clampi(int(core.scene_kind()), 0, 5)]
			var next_name: String = HudScript.tab_cycle_scene(id)
			_switch_scene(SCENE_IDS.find(next_name))
		KEY_C: water_canvas.caustics_enabled = not water_canvas.caustics_enabled
		KEY_B: water_canvas.bayer_dither_enabled = not water_canvas.bayer_dither_enabled
		KEY_T: water_canvas.ambient_enabled = not water_canvas.ambient_enabled
		KEY_R: core.reset_waves()
		KEY_F:
			world_fx.enabled = not world_fx.enabled
			world_fx.apply_visibility()
		KEY_P: sky.toggle_cycle()
		KEY_BRACKETLEFT: sky.scrub(-sky.scrub_step)
		KEY_BRACKETRIGHT: sky.scrub(sky.scrub_step)
		KEY_BACKSLASH: sky.reset_noon()
		KEY_H:
			if hud != null:
				hud.toggle_visible()
		KEY_EQUAL, KEY_PLUS, KEY_KP_ADD:
			ScaleController.step(get_window(), 1)
		KEY_MINUS, KEY_KP_SUBTRACT:
			ScaleController.step(get_window(), -1)
		KEY_0, KEY_KP_0:
			ScaleController.auto_fit(get_window())
	_update_hud()


func _view_cell(p: Vector2) -> Vector2i:
	return Vector2i(int(round(p.x * 0.5)), int(round(p.y * 0.5)))


func _handle_mouse_button(event: InputEventMouseButton) -> void:
	var p: Vector2 = event.position
	if event.button_index == MOUSE_BUTTON_LEFT:
		if event.pressed:
			core.inject_disturbance_view(p.x, p.y, CLICK_SPLASH_RADIUS, CLICK_SPLASH_STRENGTH)
			_drag_cell = _view_cell(p)
			_drag_active = true
		else:
			_drag_active = false
	elif event.button_index == MOUSE_BUTTON_RIGHT and event.pressed:
		core.inject_disturbance_view(p.x, p.y, HEAVY_SPLASH_RADIUS, HEAVY_SPLASH_STRENGTH)


func _handle_mouse_motion(event: InputEventMouseMotion) -> void:
	if not _drag_active:
		return
	if (event.button_mask & MOUSE_BUTTON_MASK_LEFT) == 0:
		_drag_active = false
		return
	var p: Vector2 = event.position
	var cell: Vector2i = _view_cell(p)
	if cell == _drag_cell:
		return
	var prev_view: Vector2 = Vector2(_drag_cell) * 2.0
	core.inject_wake_segment_view(prev_view.x, prev_view.y, p.x, p.y, DRAG_WAKE_RADIUS, DRAG_WAKE_STRENGTH)
	_drag_cell = cell


func _print_diagnostics() -> void:
	print("[game] scene=%s shader_mode=%s elapsed=%.3f" % [SCENE_IDS[int(core.scene_kind())], str(core.shader_mode()), core.elapsed()])
	print("[game] viewport=%s window=%s hdr2d=%s scale=%d" % [get_viewport().get_visible_rect().size, get_window().size, str(get_viewport().use_hdr_2d), ScaleController.current_scale(get_window())])
	print("[game] sky time=%.3f sun=%s day=%.3f night=%.3f" % [sky.time_of_day, str(sky.sun_dir()), sky.day_factor(), sky.night_factor()])
	print("[game] water uniforms set: sky_params=%s flow_params=%s" % [str(core.sky_params()), str(core.flow_params())])


func _run_capture() -> void:
	var path: String = String(_args.get("capture", ""))
	if path == "":
		return
	if bool(_args.get("diag", false)):
		await _print_diagnostics()
	for i in int(_args.get("warmup", 3)):
		await get_tree().process_frame
	await RenderingServer.frame_post_draw
	var img := Capture.grab(get_viewport())
	var encode_srgb: bool = not bool(_args.get("capture_linear", false))
	var gain: float = float(_args.get("capture_gain", 1.0))
	print("[capture] %s | scene=%s elapsed=%.3f" % [Capture.describe_image(img), SCENE_IDS[int(core.scene_kind())], core.elapsed()])
	var err := Capture.save_png(img, path, gain, encode_srgb)
	print("[capture] saved %s (err=%d)" % [path, err])
	get_tree().quit(0 if err == OK else 1)
