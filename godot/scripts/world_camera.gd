class_name WorldCamera
extends RefCounted
## Terrain-aware camera follow + zoom for the smooth-terrain world (pure model, no nodes).
##
## Direct port of the follow math in `src/smooth_terrain/camera.rs` (`rest_focus`,
## `FollowState`, `critically_damped`) and of the zoom rig in
## `src/smooth_terrain/runtime.rs` (`CameraRig`: `ZOOM_LEVELS`, wheel notches with a
## fractional accumulator, exponential zoom tween, `cover_zoom`, whole-pixel `snapped`
## focus, `projection_scale`, `zoom_scale`). `follow_camera` (`runtime.rs:2631`) is the
## target rule used by `WorldPlayer.camera_target()`.
##
## ==========================================================================================
## CONVENTION — how the main scene applies this camera to the world
## ==========================================================================================
## The whole world is authored in SCREEN-SPACE coordinates, like Bevy's baked tiles:
## a ground point `(wx, wy)` with height `z` sits at `(wx, wy - z)` (x right, y DOWN —
## Bevy: `screen = (x, y - z)`). Tiles are baked at `(tx * 256, ty * 256)` top-left,
## sprites at their projected feet, and `WorldPlayer`'s sprites likewise.
##
## Put every world node (tiles, props, water overlay rects, the `WorldPlayer`) under one
## `world_root: Node2D` that has an identity transform inside its own space, then once
## per rendered frame:
##
##     camera.step_follow(delta, player.camera_target(core))   # follow + zoom tween
##     camera.apply_to(world_root)                             # world_root transform
##
## which sets
##
##     world_root.scale    = (zoom, zoom)                      # zoom = smoothed zoom
##     world_root.position = VIEW_CENTER - camera.snapped * zoom
##
## so a world-screen point `p` lands on view pixel
##
##     view_px = VIEW_CENTER + (p - camera.snapped) * zoom      # VIEW_CENTER = (240, 135)
##
## which is exactly Bevy's projection (camera at `(snapped.x, -snapped.y)`, orthographic
## `scale = 1 / zoom`, `FixedVertical { viewport_height: 270 }`) expressed as a Node2D
## transform. `world_to_view()` / `view_to_world()` do the same mapping in code (mouse
## picking, HUD cursor) without touching the node.
##
## Pixel crispness at 480x270:
##  * `snapped` is rounded to WHOLE virtual pixels every step and smoothing never reads
##    the snapped value back, so at rest (zoom stops) the world is only ever translated by
##    integer virtual pixels; with nearest filtering (project default) texels stay crisp.
##  * Zoom stops are 0.5 / 1.0 / 1.5 / 2.0 (a wheel step lands on a stop, never between).
##    At 1.0 a world pixel is one virtual pixel (2x2 window pixels at the default 960x540
##    window); at 2.0 it is 2x2 virtual (4x4 window) pixels; at 0.5 it is 1 window pixel at
##    the default window (nearest-sampled downscale: some world pixels are dropped, as in
##    Bevy at 0.5x on a 960x540 window).
##  * 1.5x is the one stop that cannot be uniform inside a 480x270 render target: one world
##    pixel is 1.5 virtual pixels, so nearest sampling gives alternating 1/2-virtual-pixel
##    columns (2/4 window pixels at 960x540) instead of Bevy's uniform 3 window pixels.
##    It is still hard-edged (no blur), only the texel rhythm is uneven; a uniform 1.5x
##    needs the world rendered at >= 3x720x405 instead of 480x270. The zoom TWEEN between
##    stops resamples with a fractional scale for a few frames by design (same as Bevy's
##    ortho-scale tween) and settles on a crisp stop.
##  * `snapped` keeps the camera centre on the virtual-pixel grid in ALL cases; the world
##    is never translated by a fractional virtual pixel.
##
## ==========================================================================================
## API
## ==========================================================================================
##   step_follow(delta, screen_target)   follow + zoom tween + snap (call once per frame
##                                       with the explorer's projected feet `(x, y - z)`)
##   snap_to(screen_target)              hard cut (teleport): focus = rest focus, no history
##   apply_to(world_root, view_center)   apply snapped + smoothed zoom to a Node2D world root
##   zoom_by(notches)                    mouse wheel: positive = closer, whole stops
##   reset_zoom()                        middle mouse: back to 1.0x
##   focus(), snapped, zoom, smoothed_zoom, cover_zoom, zoom_scale(), projection_scale(),
##   coverage_zoom(), rest_focus(target, zoom_scale), view_half_extents(zoom, aspect),
##   world_to_view(p, view_center), view_to_world(p, view_center)
##   FollowState (inner): pure follow state — new/snap/step/focus + the camera.rs constants.
##   critically_damped(x, v, target, smooth_time, dt) -> Vector2(new_x, new_v)
##
## CLI-free and engine-free: every member is plain math so the tests run headless.

# --- Zoom stops (runtime.rs:96-102) ------------------------------------------------------
const ZOOM_LEVELS: Array = [0.5, 1.0, 1.5, 2.0]
const ZOOM_DEFAULT: float = 1.0
const ZOOM_MIN: float = 0.5
const ZOOM_MAX: float = 2.0
const VIEW_W: int = 480
const VIEW_H: int = 270
const VIEW_CENTER: Vector2 = Vector2(240.0, 135.0)
## `VIEW_HEIGHT` in runtime.rs:92 (world units visible vertically at 1x zoom).
const VIEW_HEIGHT: float = 270.0
const ZOOM_TWEEN_RATE: float = 14.0


class FollowState:
	extends RefCounted
	## Pure follow state (camera.rs:93-233). All coordinates are projected screen-space
	## pixels (x right, y DOWN); `zoom_scale = 1 / smoothed_zoom`.

	# camera.rs constants (duplicated here so the inner class is self-contained).
	const CAMERA_Y_BIAS: float = 12.0
	const FOLLOW_SMOOTH_TIME_X: float = 0.10
	const FOLLOW_SMOOTH_TIME_Y: float = 0.13
	const VERTICAL_DEADBAND: float = 8.0
	const LOOK_AHEAD_TIME_X: float = 0.25
	const LOOK_AHEAD_MAX_X: float = 24.0
	const LOOK_AHEAD_TIME_Y: float = 0.18
	const LOOK_AHEAD_MAX_Y: float = 12.0
	const LEASH_X: float = 96.0
	const LEASH_Y: float = 64.0
	const ANCHOR_VELOCITY_RATE: float = 7.0
	const ANCHOR_VELOCITY_MAX_X: float = 240.0
	const ANCHOR_VELOCITY_MAX_Y: float = 420.0
	const FOCUS_VELOCITY_MAX_X: float = 420.0
	const FOCUS_VELOCITY_MAX_Y: float = 640.0
	const TELEPORT_SNAP_DISTANCE: float = 360.0
	const MAX_STEP_SECS: float = 0.1

	## Continuous camera centre in projected screen coordinates, including bias/look-ahead.
	var focus: Vector2 = Vector2.ZERO
	## Deadband-filtered projected player anchor (before bias and look-ahead).
	var anchor: Vector2 = Vector2.ZERO
	## Previous step's anchor, used to derive screen-space velocity.
	var last_anchor: Vector2 = Vector2.ZERO
	## Low-passed anchor velocity (px/s).
	var anchor_velocity: Vector2 = Vector2.ZERO
	## Critically damped spring velocity of the camera focus (px/s).
	var focus_velocity: Vector2 = Vector2.ZERO

	func _init(screen_target: Vector2 = Vector2.ZERO, zoom_scale: float = 1.0) -> void:
		snap(screen_target, zoom_scale)

	## Camera focus at rest for a projected player position (camera.rs:87-89).
	static func rest_focus(screen_target: Vector2, zoom_scale: float) -> Vector2:
		return screen_target - Vector2(0.0, CAMERA_Y_BIAS * zoom_scale)

	## Hard-cut to `screen_target` and clear all follow history (camera.rs:126-132).
	func snap(screen_target: Vector2, zoom_scale: float) -> void:
		focus = rest_focus(screen_target, zoom_scale)
		anchor = screen_target
		last_anchor = screen_target
		anchor_velocity = Vector2.ZERO
		focus_velocity = Vector2.ZERO

	## Exact closed-form critically damped spring step. Takes/returns (x, v) because
	## GDScript has no by-reference floats (camera.rs:244-266).
	static func spring(current: float, velocity: float, target: float, smooth_time: float, dt: float) -> Vector2:
		var st: float = maxf(smooth_time, 1.0e-4)
		var omega: float = 2.0 / st
		var x0: float = current - target
		var v0: float = velocity
		var b: float = v0 + omega * x0
		var decay: float = exp(-omega * dt)
		var x: float = (x0 + b * dt) * decay
		var v: float = (v0 - omega * b * dt) * decay
		if is_finite(x) and is_finite(v):
			return Vector2(target + x, v)
		return Vector2(target, 0.0)

	## Advance the follow by `dt` seconds toward the player's projected `screen_target`
	## (camera.rs:137-233). `zoom_scale` is `1 / smoothed_zoom`.
	func step(dt: float, screen_target: Vector2, zoom_scale: float) -> void:
		if not is_finite(dt) or not is_finite(zoom_scale) or zoom_scale <= 0.0:
			return
		if not is_finite(screen_target.x) or not is_finite(screen_target.y):
			return
		var d: float = clampf(dt, 0.0, MAX_STEP_SECS)
		if d <= 0.0:
			return

		# Safety hard cut for teleports that did not go through snap(): no walk, cliff drop
		# or frame hitch moves the projected target this far in one step.
		if (screen_target - anchor).length_squared() > TELEPORT_SNAP_DISTANCE * TELEPORT_SNAP_DISTANCE:
			snap(screen_target, zoom_scale)
			return

		# Vertical deadband: only the overflow beyond the band moves the anchor.
		var deadband: float = VERTICAL_DEADBAND * zoom_scale
		var dy: float = screen_target.y - anchor.y
		if absf(dy) > deadband:
			anchor.y = screen_target.y - signf(dy) * deadband
		anchor.x = screen_target.x

		# Eased look-ahead from the anchor's screen velocity (not the raw target).
		var raw_velocity := Vector2(
			clampf((anchor.x - last_anchor.x) / d, -ANCHOR_VELOCITY_MAX_X, ANCHOR_VELOCITY_MAX_X),
			clampf((anchor.y - last_anchor.y) / d, -ANCHOR_VELOCITY_MAX_Y, ANCHOR_VELOCITY_MAX_Y))
		var velocity_k: float = 1.0 - exp(-ANCHOR_VELOCITY_RATE * d)
		anchor_velocity += (raw_velocity - anchor_velocity) * velocity_k
		last_anchor = anchor

		var lead := Vector2(
			clampf(anchor_velocity.x * LOOK_AHEAD_TIME_X, -LOOK_AHEAD_MAX_X * zoom_scale, LOOK_AHEAD_MAX_X * zoom_scale),
			clampf(anchor_velocity.y * LOOK_AHEAD_TIME_Y, -LOOK_AHEAD_MAX_Y * zoom_scale, LOOK_AHEAD_MAX_Y * zoom_scale))
		var bias: float = CAMERA_Y_BIAS * zoom_scale
		var goal: Vector2 = anchor + lead - Vector2(0.0, bias)

		# Separate critically damped springs per axis, time constants scaled by zoom_scale.
		var smooth_time_x: float = FOLLOW_SMOOTH_TIME_X * zoom_scale
		var smooth_time_y: float = FOLLOW_SMOOTH_TIME_Y * zoom_scale
		var rx: Vector2 = spring(focus.x, focus_velocity.x, goal.x, smooth_time_x, d)
		focus.x = rx.x
		focus_velocity.x = rx.y
		var ry: Vector2 = spring(focus.y, focus_velocity.y, goal.y, smooth_time_y, d)
		focus.y = ry.x
		focus_velocity.y = ry.y
		focus_velocity = Vector2(
			clampf(focus_velocity.x, -FOCUS_VELOCITY_MAX_X, FOCUS_VELOCITY_MAX_X),
			clampf(focus_velocity.y, -FOCUS_VELOCITY_MAX_Y, FOCUS_VELOCITY_MAX_Y))

		# Leash around the player's actual projected position.
		var leash := Vector2(LEASH_X * zoom_scale, LEASH_Y * zoom_scale)
		focus.x = clampf(focus.x, screen_target.x - leash.x, screen_target.x + leash.x)
		focus.y = clampf(focus.y, screen_target.y - leash.y, screen_target.y + leash.y)


# --- CameraRig state (runtime.rs:238-358) ------------------------------------------------
## Whole-pixel camera centre (projected screen coords) — what the world root uses.
var snapped: Vector2 = Vector2.ZERO
## Zoom target written by mouse-wheel input (always one of ZOOM_LEVELS).
var zoom: float = ZOOM_DEFAULT
## Exponentially smoothed zoom applied to the world projection.
var smoothed_zoom: float = ZOOM_DEFAULT
## World coverage for overlays (water): follows zoom-out at once, shrinks when settled.
var cover_zoom: float = ZOOM_DEFAULT
## Fractional wheel/trackpad notches accumulated until the next whole stop.
var wheel_accum: float = 0.0
## Terrain-aware follow state (pure math above).
var follow: FollowState = FollowState.new()


## Creates a rig focused on a projected screen-space target `(x, y - z)` at 1x zoom.
func _init(screen_target: Vector2 = Vector2.ZERO) -> void:
	follow = FollowState.new(screen_target, 1.0)
	var f: Vector2 = follow.focus
	snapped = Vector2(round(f.x), round(f.y))
	zoom = ZOOM_DEFAULT
	smoothed_zoom = ZOOM_DEFAULT
	cover_zoom = ZOOM_DEFAULT
	wheel_accum = 0.0


## Continuous camera centre in projected screen coords, including bias and look-ahead.
func focus() -> Vector2:
	return follow.focus


## Jump straight to a projected screen-space target (seed / biome teleport): hard-cut the
## follow state so no spring velocity or look-ahead carries across the map.
func snap_to(screen_target: Vector2) -> void:
	follow.snap(screen_target, zoom_scale())
	snapped = Vector2(round(follow.focus.x), round(follow.focus.y))


## Advance the follow + zoom tween by `dt` seconds toward the explorer's projected
## screen-space target. Whole virtual-pixel snapping happens here, after the continuous
## focus has moved; smoothing never reads the snapped value back.
func step_follow(delta: float, screen_target: Vector2) -> void:
	var dt: float = clampf(delta, 0.0, 0.1)
	# Snappy exponential zoom tween between pixel-art stops; snap the last sub-0.5%.
	var zoom_k: float = 1.0 - exp(-dt * ZOOM_TWEEN_RATE)
	smoothed_zoom += (zoom - smoothed_zoom) * zoom_k
	# Overlay coverage grows at once for zoom-out, shrinks only when the tween settles.
	if zoom < cover_zoom:
		cover_zoom = zoom
	if absf(zoom - smoothed_zoom) < 0.0005:
		smoothed_zoom = zoom
		cover_zoom = zoom
	follow.step(dt, screen_target, zoom_scale())
	snapped = Vector2(round(follow.focus.x), round(follow.focus.y))


## Framing scale relative to the default zoom (`1 / smoothed_zoom`): bias, deadband,
## look-ahead and leash shrink/grow with the visible world rect.
func zoom_scale() -> float:
	return ZOOM_DEFAULT / clampf(smoothed_zoom, ZOOM_MIN, ZOOM_MAX)


## Step the zoom target by whole wheel notches (positive = closer, negative = wider),
## clamping at the first/last stop. Fractional notches accumulate until one whole line.
func zoom_by(notches: float) -> void:
	if not is_finite(notches):
		return
	wheel_accum += notches
	var steps_f: float = float(int(wheel_accum))  # trunc toward zero
	if steps_f == 0.0:
		return
	wheel_accum -= steps_f
	var steps: int = int(steps_f)
	var current: int = 1
	for i in range(ZOOM_LEVELS.size()):
		if absf(float(ZOOM_LEVELS[i]) - zoom) < 0.01:
			current = i
			break
	var last: int = ZOOM_LEVELS.size() - 1
	var next_i: int = clampi(current + steps, 0, last)
	zoom = float(ZOOM_LEVELS[next_i])
	# At a stop limit, drop leftover scroll so reversing direction responds at once.
	if next_i == current or next_i == 0 or next_i == last:
		wheel_accum = 0.0


## Return to the default 1x view (middle mouse button).
func reset_zoom() -> void:
	zoom = ZOOM_DEFAULT
	wheel_accum = 0.0


## Orthographic projection scale for the smoothed zoom (larger scale = wider view).
func projection_scale() -> float:
	return 1.0 / clampf(smoothed_zoom, ZOOM_MIN, ZOOM_MAX)


## Zoom whose world extents cover overlays: grows at once for zoom-out, shrinks once the
## zoom-in tween settles.
func coverage_zoom() -> float:
	return clampf(cover_zoom, ZOOM_MIN, ZOOM_MAX)


## Apply the camera to a world root whose children live in screen-space coordinates.
## `view_center` is the 480x270 view centre; the root is scaled by the smoothed zoom and
## translated so `snapped` sits at the view centre.
func apply_to(world_root: Node2D, view_center: Vector2 = VIEW_CENTER) -> void:
	var z: float = clampf(smoothed_zoom, ZOOM_MIN, ZOOM_MAX)
	world_root.scale = Vector2(z, z)
	world_root.position = view_center - snapped * z


## Map a world screen-space point to a 480x270 view pixel.
func world_to_view(world_p: Vector2, view_center: Vector2 = VIEW_CENTER) -> Vector2:
	var z: float = clampf(smoothed_zoom, ZOOM_MIN, ZOOM_MAX)
	return view_center + (world_p - snapped) * z


## Map a 480x270 view pixel back to world screen-space coordinates (mouse picking).
func view_to_world(view_p: Vector2, view_center: Vector2 = VIEW_CENTER) -> Vector2:
	var z: float = clampf(smoothed_zoom, ZOOM_MIN, ZOOM_MAX)
	return snapped + (view_p - view_center) / z


## Camera focus for a resting explorer, `(x, y - z) - (0, CAMERA_Y_BIAS * zoom_scale)`.
static func rest_focus(screen_target: Vector2, zoom_scale: float) -> Vector2:
	return FollowState.rest_focus(screen_target, zoom_scale)


## Closed-form critically damped spring step shared with the tests (camera.rs:244-266).
## Returns `Vector2(new_x, new_v)`.
static func critically_damped(current: float, velocity: float, target: float, smooth_time: float, dt: float) -> Vector2:
	return FollowState.spring(current, velocity, target, smooth_time, dt)


## Half extents (world px) of the view rect at `zoom` for a viewport `aspect` (w/h);
## mirror of runtime.rs `view_half_extents` (fallback aspect 480/270, min aspect 1.0).
static func view_half_extents(zoom: float, aspect: float = float(VIEW_W) / float(VIEW_H)) -> Vector2:
	var a: float = aspect
	if not is_finite(a) or a <= 0.2:
		a = float(VIEW_W) / float(VIEW_H)
	var z: float = clampf(zoom, ZOOM_MIN, ZOOM_MAX)
	return Vector2((VIEW_HEIGHT * 0.5) * maxf(a, 1.0) / z, (VIEW_HEIGHT * 0.5) / z)
