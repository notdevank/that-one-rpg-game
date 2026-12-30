extends Node
## Emerald Cenote Lagoon — main entry point.
##
## The main game is the infinite smooth-terrain RPG world (`scripts/world.gd`).
## The six fixed 480x270 water scenes remain available as a development test bed:
##   godot --path godot -- --water-scene [--scene 0..5] [--capture out.png]
## CLI flags consumed by the world: --seed N --no-hud --capture out.png --warmup N.

func _ready() -> void:
	var argv := OS.get_cmdline_user_args()
	var water := false
	for a in argv:
		if a == "--water-scene" or a == "--water":
			water = true
			break
	if water:
		add_child(load("res://scripts/water_scene.gd").new())
	else:
		add_child(load("res://scripts/world.gd").new())
