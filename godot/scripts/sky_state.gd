extends RefCounted
## Day/night sky state — direct port of the Bevy `SkyState` (src/sky_pass.rs:36-147).
## Owns time-of-day, the solar/lunar arc, cloud coverage & wind. Every getter mirrors the
## Rust math so the water/sky/world shaders receive identical uniform values.

class_name SkyState

const SKY_TEX_WIDTH := 512
const SKY_TEX_HEIGHT := 256

var time_of_day: float = 0.5      ## 0 = midnight, 0.25 = sunrise, 0.5 = noon, 0.75 = sunset
var auto_cycle: bool = true       ## advance time_of_day automatically (toggle with P)
var day_length_secs: float = 300.0
var scrub_step: float = 0.02
var cloud_coverage: float = 0.53
var cloud_wind: Vector2 = Vector2(7.0, 2.5)
var cloud_time: float = 0.0
var weather_light: float = 1.0


static func _smoothstep(e0: float, e1: float, x: float) -> float:
	var t: float = clampf((x - e0) / (e1 - e0), 0.0, 1.0)
	return t * t * (3.0 - 2.0 * t)


static func _fposmod(x: float, m: float) -> float:
	var r: float = fposmod(x, m)
	return r


func advance(dt: float) -> void:
	cloud_time += dt
	if auto_cycle:
		time_of_day = fposmod(time_of_day + dt / maxf(day_length_secs, 1.0), 1.0)


## Unit vector toward the sun (+X east/screen-right, +Y up, +Z south/screen-down).
## Arc runs east → high north → west so the sun passes through the northern sky that the
## 3/4-top-down water reflects.
func sun_dir() -> Vector3:
	var phase: float = (time_of_day - 0.25) * TAU
	var u: Vector3 = Vector3(0.98, 0.0, -0.20).normalized()
	var v: Vector3 = Vector3(0.0, 0.78, -0.56).normalized()
	return (u * cos(phase) + v * sin(phase)).normalized()


## Moon sits opposite the sun (full moon at midnight, high in the north).
func moon_dir() -> Vector3:
	return -sun_dir()


## Active light direction: sun while above the horizon, otherwise the moon.
func light_dir() -> Vector3:
	var s: Vector3 = sun_dir()
	return s if s.y > 0.0 else -s


## 0..1 daylight amount (smooth twilight ramp around the horizon).
func day_factor() -> float:
	return _smoothstep(-0.06, 0.30, sun_dir().y)


## 1 at deep night, 0 by day.
func night_factor() -> float:
	return 1.0 - _smoothstep(-0.22, 0.02, sun_dir().y)


## 0..1 golden-hour band (peaks while the sun sits near the horizon).
func twilight_factor() -> float:
	return clampf((1.0 - day_factor()) * (1.0 - night_factor()), 0.0, 1.0)


## Active light strength for cloud lighting & ground shadows: sun by day, fainter moon at night.
func light_strength() -> float:
	var s: Vector3 = sun_dir()
	var clear: float
	if s.y > 0.0:
		clear = _smoothstep(0.0, 0.18, s.y)
	else:
		clear = 0.34 * _smoothstep(0.0, 0.18, -s.y)
	return clear * clampf(weather_light, 0.0, 1.0)


## Sun disc visibility (fades as the body dips below the horizon).
func sun_visibility() -> float:
	return _smoothstep(-0.02, 0.04, sun_dir().y)


func moon_visibility() -> float:
	return _smoothstep(-0.02, 0.04, moon_dir().y)


## Format time-of-day as `HH:MM` for the HUD.
func clock_label() -> String:
	var mins: int = int(round(fposmod(time_of_day, 1.0) * 1440.0)) % 1440
	return "%02d:%02d" % [int(mins / 60), mins % 60]


## `[` / `]` scrub (wraps around the day). Matches Bevy's rem_euclid wrap.
func scrub(delta: float) -> void:
	time_of_day = fposmod(time_of_day + delta, 1.0)


## `\` reset to noon.
func reset_noon() -> void:
	time_of_day = 0.5


func toggle_cycle() -> void:
	auto_cycle = not auto_cycle
