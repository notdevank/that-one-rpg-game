extends SceneTree
## Headless checks for SkyState against the Bevy formulas (src/sky_pass.rs).

var fails: int = 0

func check(cond: bool, msg: String) -> void:
	if not cond:
		fails += 1
		print("FAIL: ", msg)

func fapprox(a: float, b: float, eps: float = 1e-4) -> bool:
	return absf(a - b) <= eps

func smoothstep(e0: float, e1: float, x: float) -> float:
	var t: float = clampf((x - e0) / (e1 - e0), 0.0, 1.0)
	return t * t * (3.0 - 2.0 * t)

func _init() -> void:
	var sky = load("res://scripts/sky_state.gd").new()
	# defaults
	check(fapprox(sky.time_of_day, 0.5), "default noon")
	check(sky.auto_cycle, "default auto cycle")
	check(fapprox(sky.day_length_secs, 300.0), "day length")
	check(fapprox(sky.cloud_coverage, 0.53), "cloud coverage")
	check(sky.clock_label() == "12:00", "noon clock: %s" % sky.clock_label())

	# noon solar arc
	var s: Vector3 = sky.sun_dir()
	var v: Vector3 = Vector3(0.0, 0.78, -0.56).normalized()
	check(s.distance_to(v) < 1e-4, "noon sun_dir %s" % s)
	check(fapprox(sky.day_factor(), 1.0), "noon day")
	check(fapprox(sky.night_factor(), 0.0), "noon night")
	check(fapprox(sky.twilight_factor(), 0.0), "noon twilight")
	check(fapprox(sky.light_strength(), 1.0), "noon light strength")
	check(fapprox(sky.sun_visibility(), 1.0), "noon sun vis")
	check(fapprox(sky.moon_visibility(), 0.0), "noon moon vis")
	check(sky.light_dir().distance_to(s) < 1e-5, "noon light dir = sun")

	# midnight
	sky.time_of_day = 0.0
	check(sky.clock_label() == "00:00", "midnight clock: %s" % sky.clock_label())
	check(fapprox(sky.day_factor(), 0.0), "midnight day")
	check(fapprox(sky.night_factor(), 1.0), "midnight night")
	check(fapprox(sky.twilight_factor(), 0.0), "midnight twilight")
	check(fapprox(sky.light_strength(), 0.34), "midnight light strength %f" % sky.light_strength())
	check(fapprox(sky.moon_visibility(), 1.0), "midnight moon vis")
	check(fapprox(sky.sun_visibility(), 0.0), "midnight sun vis")
	check(sky.light_dir().distance_to(sky.moon_dir()) < 1e-5, "midnight light dir = moon")

	# sunrise (0.25): sun on horizon, twilight band active
	sky.time_of_day = 0.25
	var sr: Vector3 = sky.sun_dir()
	check(fapprox(sr.x, Vector3(0.98, 0.0, -0.20).normalized().x, 1e-4), "sunrise sun x")
	check(absf(sky.sun_dir().y) < 0.02, "sunrise sun near horizon y=%f" % sky.sun_dir().y)
	check(sky.twilight_factor() > 0.85 and sky.twilight_factor() < 0.95, "sunrise twilight %f" % sky.twilight_factor())
	check(fapprox(sky.day_factor(), smoothstep(-0.06, 0.30, sr.y)), "sunrise day matches formula")

	# advance: auto cycle wraps; cloud time always advances
	var sky2 = load("res://scripts/sky_state.gd").new()
	sky2.time_of_day = 0.999
	sky2.advance(1.0)
	check(fapprox(sky2.cloud_time, 1.0), "cloud_time advances")
	check(sky2.time_of_day < 0.01, "time wraps: %f" % sky2.time_of_day)
	sky2.auto_cycle = false
	var t_before: float = sky2.time_of_day
	sky2.advance(5.0)
	check(fapprox(sky2.time_of_day, t_before), "paused cycle keeps time")
	check(fapprox(sky2.cloud_time, 6.0), "cloud_time advances while paused")

	# scrub / reset / clock formatting
	sky2.time_of_day = 0.5
	sky2.scrub(0.02)
	check(fapprox(sky2.time_of_day, 0.52), "scrub forward")
	sky2.scrub(-0.54)  # wraps around 0
	check(sky2.time_of_day >= 0.0 and sky2.time_of_day < 1.0, "scrub wraps: %f" % sky2.time_of_day)
	sky2.reset_noon()
	check(fapprox(sky2.time_of_day, 0.5), "reset noon")
	sky2.time_of_day = 0.5 + 0.5 / 1440.0 * 3.0  # 12:03
	check(sky2.clock_label() == "12:02", "clock rounding: %s" % sky2.clock_label())

	if fails == 0:
		print("SKY STATE TEST PASS")
	else:
		print("SKY STATE TEST FAIL: %d" % fails)
	quit(1 if fails > 0 else 0)
