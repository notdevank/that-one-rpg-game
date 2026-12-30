extends RefCounted
## Integer window scaling for the 480x270 canvas, matching the Bevy keys
## (src/water.rs :: update_integer_pixel_scale, LOCK_INTEGER_SCALING = true):
##   '+' (Equal / NumpadAdd)        one integer step larger   -> window 480*s x 270*s
##   '-' (Minus / NumpadSubtract)   one integer step smaller  -> window 480*s x 270*s
##   '0' (Digit0 / Numpad0)         auto-fit: largest integer s that fits the screen
## Bevy scales the canvas transform inside a fixed window; under Godot's
## stretch mode "viewport" + scale_mode "integer" the engine already scales the
## rendered 480x270 canvas to the window by an integer factor and letterboxes,
## so the keys resize the *window* instead. s is clamped to [1, MAX_SCALE].
## niri may tile the window to a different shape than requested; the engine then
## simply uses the largest integer scale that fits that shape (intended).
## Use via: const ScaleController := preload("res://scripts/scale_controller.gd")

const VIEW_SIZE := Vector2i(480, 270)
const DEFAULT_SCALE := 2        # Bevy DEFAULT_PIXEL_SCALE; window override in project.godot
const MIN_SCALE := 1
const MAX_SCALE := 4            # scaffold cap (Bevy allowed up to 8)


static func clamp_scale(scale: int) -> int:
	return clampi(scale, MIN_SCALE, MAX_SCALE)


static func window_size_for_scale(scale: int) -> Vector2i:
	return VIEW_SIZE * clamp_scale(scale)


## Largest integer scale whose window fits inside `screen_size` (at least 1).
static func fit_scale(screen_size: Vector2i) -> int:
	return clampi(mini(screen_size.x / VIEW_SIZE.x, screen_size.y / VIEW_SIZE.y), MIN_SCALE, MAX_SCALE)


## Integer scale currently shown, derived from the actual window size the
## compositor gave us (Bevy: active_scale).
static func current_scale(window: Window) -> int:
	return fit_scale(window.size)


static func apply_scale(window: Window, scale: int) -> int:
	var s := clamp_scale(scale)
	window.size = window_size_for_scale(s)
	return s


## '+'/'-' handler: step from whatever is shown now, clamped to [1, MAX_SCALE].
static func step(window: Window, delta: int) -> int:
	return apply_scale(window, current_scale(window) + delta)


## '0' handler: auto-fit to the screen the window is on.
static func auto_fit(window: Window) -> int:
	var screen := DisplayServer.screen_get_size(window.current_screen)
	if screen.x <= 0 or screen.y <= 0:
		screen = DisplayServer.screen_get_size()
	return apply_scale(window, fit_scale(screen))
