extends CanvasLayer
class_name WorldHud
## Main-world HUD — mirrors the Bevy smooth-terrain HUD (src/smooth_terrain/runtime.rs
## spawn_hud / update_hud): bottom-left panel, 1px border, radius 4, muted green accent,
## 11 px text, multi-line status + controls. Drawn above the world on layer 100.

const VIEW_W := 480
const VIEW_H := 270

const BG_COLOR := Color(0.03, 0.045, 0.06, 0.74)
const BORDER_COLOR := Color(0.74, 0.86, 0.60, 0.38)
const TEXT_COLOR := Color(0.94, 0.97, 0.90, 0.96)
const FONT_SIZE := 10

const CONTROLS_LINE := "WASD move · Shift sprint · Space hop · Wheel zoom · MMB reset · N/R seed · B biome · P cycle · [ ] time · H HUD"

var panel: PanelContainer
var label: Label
var text: String = "Smooth terrain..."
var _visible: bool = true


func _init() -> void:
	layer = 100
	_build()


func _build() -> void:
	panel = PanelContainer.new()
	panel.name = "WorldHudPanel"
	panel.mouse_filter = Control.MOUSE_FILTER_IGNORE
	var style := StyleBoxFlat.new()
	style.bg_color = BG_COLOR
	style.border_color = BORDER_COLOR
	style.set_border_width_all(1)
	style.set_corner_radius_all(4)
	style.content_margin_left = 9.0
	style.content_margin_right = 9.0
	style.content_margin_top = 5.0
	style.content_margin_bottom = 5.0
	panel.add_theme_stylebox_override("panel", style)
	panel.anchor_left = 0.0
	panel.anchor_right = 0.0
	panel.anchor_top = 1.0
	panel.anchor_bottom = 1.0
	panel.offset_left = 8.0
	panel.offset_right = VIEW_W - 8.0
	panel.offset_top = -8.0
	panel.offset_bottom = -8.0
	panel.grow_vertical = Control.GROW_DIRECTION_BEGIN

	label = Label.new()
	label.name = "WorldHudLabel"
	label.mouse_filter = Control.MOUSE_FILTER_IGNORE
	label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	label.add_theme_font_size_override("font_size", FONT_SIZE)
	label.add_theme_color_override("font_color", TEXT_COLOR)
	label.text = text
	panel.add_child(label)
	add_child(panel)


func set_text(new_text: String) -> void:
	if new_text == text:
		return
	text = new_text
	if label != null:
		label.text = new_text


## Build the HUD text from a state dictionary:
##   seed:int, tile:Vector2i, biome:String, z:float, tier:int, water:String,
##   zoom:float, tiles:int, fps:int, ground:String, time:String, cycle:bool,
##   [line4:String optional]
func update_state(s: Dictionary) -> void:
	var line1 := "Seed %d · (%d, %d) %s · z %.0f tier %d · %s · %.1f× · %d tiles · %d FPS" % [
		int(s.get("seed", 0)), int((s.get("tile", Vector2i.ZERO) as Vector2i).x), int((s.get("tile", Vector2i.ZERO) as Vector2i).y),
		str(s.get("biome", "?")), float(s.get("z", 0.0)), int(s.get("tier", 0)), str(s.get("water", "dry")),
		float(s.get("zoom", 1.0)), int(s.get("tiles", 0)), int(s.get("fps", 0))]
	var line3 := "Ground %s · %s · cycle %s" % [
		str(s.get("ground", "G1 grass")), str(s.get("time", "12:00")), "ON" if bool(s.get("cycle", true)) else "OFF"]
	var full := line1 + "\n" + CONTROLS_LINE + "\n" + line3
	if s.has("line4") and str(s["line4"]) != "":
		full += "\n" + str(s["line4"])
	set_text(full)


func toggle_visible() -> void:
	_visible = not _visible
	if panel != null:
		panel.visible = _visible


func is_hud_visible() -> bool:
	return _visible
