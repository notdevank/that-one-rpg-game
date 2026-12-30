class_name WorldWaterSim
extends RefCounted
## GPU open-world water PDE (pure GDScript + GDShader, no GDExtension).
##
## Bevy's open-world water steps `WaterSim` (Beach mode, 9-point damped wave stencil, 60 Hz
## × 2 substeps) on a half-res grid (`view_w/2 × view_h/2`) and uploads the packed
## `sim_tex` (`R = 0.5 + h/3`, `G/B = 0.5 + 0.45 dh/dx,dy`, `A = foam`). In the Bevy world
## nothing injects into this grid by default (the player only leaves the shader-side wake
## trail), so the field is calm and `sim_tex` is the constant calm value
## `(128, 128, 128, 0)`. This class therefore:
##  * binds a 1×1 calm texture (identical look, zero GPU cost) until something injects;
##  * on `inject_view()` activates two ping-pong RGBAH SubViewports (A reads B's previous
##    texture, B reads A's fresh texture = one 60 Hz tick of two substeps) plus a pack
##    SubViewport that renders the packed sim texture `sim_texture()` samples;
##  * renders at most one 60 Hz tick per rendered frame while active (Bevy runs up to 4
##    ticks per frame; a slow frame here runs the PDE in slow motion, documented);
##  * drops back to the calm texture after `CALM_SECS` without injection.
##
## The step shader (`res://shaders/world_water_sim.gdshader`) ports
## `WaterSim::step_physics_substep` (Beach path), `damp_non_sea_cells` and `pack_sim_rgba`.

const SHADER_PATH := "res://shaders/world_water_sim.gdshader"
const FIXED_DT := 1.0 / 60.0
## Seconds without injection before the field is treated as calm again.
const CALM_SECS := 40.0

var view_w: int = 0
var view_h: int = 0
var sim_w: int = 0
var sim_h: int = 0
## True while the PDE is live (an injection happened recently).
var active: bool = false
## Diagnostic counters.
var step_frames: int = 0
var inject_count: int = 0

var _parent: Node = null
var _built: bool = false
var _shader: Shader = null
var _state_vp: Array = []        # 2 ping-pong SubViewports
var _state_mat: Array = []       # 2 step ShaderMaterials
var _pack_vp: SubViewport = null
var _pack_mat: ShaderMaterial = null
var _calm_tex: ImageTexture = null
var _meta_tex: Texture2D = null
var _flow_tex: Texture2D = null
var _pending_inject := Vector4.ZERO
var _inject_armed: bool = false
var _since_inject: float = 0.0
var _need_clear: bool = false
var _force_pass: bool = false


func _init() -> void:
	var img := Image.create(1, 1, false, Image.FORMAT_RGBA8)
	img.set_pixel(0, 0, Color8(128, 128, 128, 0))
	_calm_tex = ImageTexture.create_from_image(img)


## Attach to the layer node and (re)bind the view textures the PDE reads.
func configure(parent: Node, view_w_: int, view_h_: int, meta_tex: Texture2D, flow_tex: Texture2D) -> void:
	_parent = parent
	var w: int = maxi(2, view_w_)
	var h: int = maxi(2, view_h_)
	_meta_tex = meta_tex
	_flow_tex = flow_tex
	if w != view_w or h != view_h:
		view_w = w
		view_h = h
		sim_w = w / 2
		sim_h = h / 2
		if _built:
			_free_viewports()
			active = false
	# Textures are recreated on view resize: rebind.
	if _built:
		for m in _state_mat:
			(m as ShaderMaterial).set_shader_parameter("meta_tex", _meta_tex)
			(m as ShaderMaterial).set_shader_parameter("flow_tex", _flow_tex)
		if _pack_mat != null:
			_pack_mat.set_shader_parameter("meta_tex", _meta_tex)
			_pack_mat.set_shader_parameter("flow_tex", _flow_tex)


func is_active() -> bool:
	return active


## Texture bound to the water shader's `sim_tex`: the packed pack-pass output while active,
## else the 1×1 calm texture.
func sim_texture() -> Texture2D:
	if active and _built and _pack_vp != null:
		return _pack_vp.get_texture()
	return _calm_tex


## Queue a radial disturbance (view px centre, view px radius) like
## `WaterSim::inject_disturbance_view` (sim grid is half-res, y foreshortening 0.64).
func inject_view(vx: float, vy: float, radius_px: float, strength: float) -> void:
	if _parent == null or not _parent.is_inside_tree():
		return
	_ensure_built()
	var cx: float = vx * 0.5
	var cy: float = vy * 0.5
	var r: float = maxf(radius_px * 0.5, 0.5)
	_pending_inject = Vector4(cx, cy, r, strength)
	_inject_armed = true
	_force_pass = true
	active = true
	_since_inject = 0.0
	inject_count += 1
	for m in _state_mat:
		(m as ShaderMaterial).set_shader_parameter("u_inject", _pending_inject)


## Reset the wave field to calm (drops the ping-pong viewports).
func reset_waves() -> void:
	active = false
	_inject_armed = false
	_pending_inject = Vector4.ZERO
	_force_pass = false
	_since_inject = 0.0
	_need_clear = true
	if _built:
		_set_update_mode(SubViewport.UPDATE_DISABLED)


## Per rendered frame: advance at most one 60 Hz tick (2 substeps) while active.
func advance(ticks: int, dt: float) -> void:
	if not active:
		return
	if not _built:
		return
	_since_inject += dt
	if _since_inject > CALM_SECS:
		reset_waves()
		return
	var run: bool = ticks > 0 or _force_pass
	_force_pass = false
	if not run:
		return
	# Arm the one-shot injection on the first substep (viewport A renders first).
	(_state_mat[0] as ShaderMaterial).set_shader_parameter("u_inject_armed", 1.0 if _inject_armed else 0.0)
	(_state_mat[1] as ShaderMaterial).set_shader_parameter("u_inject_armed", 0.0)
	_inject_armed = false
	_set_update_mode(SubViewport.UPDATE_ONCE)
	step_frames += 1


func _set_update_mode(mode: int) -> void:
	if not _built:
		return
	for vp in _state_vp:
		(vp as SubViewport).render_target_update_mode = mode
	if _pack_vp != null:
		_pack_vp.render_target_update_mode = mode


func _make_viewport(w: int, h: int, mode: int, mat_out: Array) -> SubViewport:
	var vp := SubViewport.new()
	vp.size = Vector2i(w, h)
	vp.disable_3d = true
	vp.transparent_bg = false
	vp.handle_input_locally = false
	vp.gui_disable_input = true
	vp.msaa_2d = Viewport.MSAA_DISABLED
	vp.use_hdr_2d = true
	vp.render_target_update_mode = SubViewport.UPDATE_DISABLED
	_parent.add_child(vp)
	var rect := ColorRect.new()
	rect.position = Vector2.ZERO
	rect.size = Vector2(w, h)
	rect.color = Color.WHITE
	rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	rect.focus_mode = Control.FOCUS_NONE
	var mat := ShaderMaterial.new()
	mat.shader = _shader
	mat.set_shader_parameter("u_mode", mode)
	mat.set_shader_parameter("u_sim_size", Vector2(float(w), float(h)))
	mat.set_shader_parameter("u_view_size", Vector2(float(view_w), float(view_h)))
	mat.set_shader_parameter("meta_tex", _meta_tex)
	mat.set_shader_parameter("flow_tex", _flow_tex)
	rect.material = mat
	vp.add_child(rect)
	mat_out.append(mat)
	return vp


func _ensure_built() -> void:
	if _built:
		return
	if _parent == null or not _parent.is_inside_tree():
		return
	if _shader == null:
		_shader = load(SHADER_PATH)
	if _shader == null:
		return
	_built = true
	var mats_a: Array = []
	var mats_b: Array = []
	_state_vp.append(_make_viewport(sim_w, sim_h, 0, mats_a))
	_state_mat.append(mats_a[0])
	_state_vp.append(_make_viewport(sim_w, sim_h, 0, mats_b))
	_state_mat.append(mats_b[0])
	var pack_mats: Array = []
	_pack_vp = _make_viewport(sim_w, sim_h, 1, pack_mats)
	_pack_mat = pack_mats[0]
	# Ping-pong: A reads B's last-frame texture, B reads A's fresh texture, pack reads B.
	(_state_mat[0] as ShaderMaterial).set_shader_parameter("state_tex", (_state_vp[1] as SubViewport).get_texture())
	(_state_mat[1] as ShaderMaterial).set_shader_parameter("state_tex", (_state_vp[0] as SubViewport).get_texture())
	_pack_mat.set_shader_parameter("state_tex", (_state_vp[1] as SubViewport).get_texture())
	_need_clear = false


func _free_viewports() -> void:
	if not _built:
		return
	for vp in _state_vp:
		if is_instance_valid(vp):
			(vp as Node).queue_free()
	if _pack_vp != null and is_instance_valid(_pack_vp):
		_pack_vp.queue_free()
	_state_vp.clear()
	_state_mat.clear()
	_pack_vp = null
	_pack_mat = null
	_built = false


func debug_info() -> Dictionary:
	return {
		"view_w": view_w, "view_h": view_h, "sim_w": sim_w, "sim_h": sim_h,
		"active": active, "built": _built, "step_frames": step_frames,
		"inject_count": inject_count, "calm": not active,
	}
