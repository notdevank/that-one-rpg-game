class_name GameHud
extends CanvasLayer
## Port of the Bevy shared HUD overlay (`src/hud.rs`: `setup_hud`, `toggle_hud`, `update_hud_text`).
##
## A bottom status panel holding one wrapping Label, drawn on CanvasLayer 100 so it stays
## above the post-process layer (PostFX = 70) and is never bloomed/tonemapped.
##
## Usage from the main scene (the HUD owns NO input handling — the main scene reads `H` and
## calls toggle_visible()):
##
##     var hud := GameHud.new()
##     add_child(hud)                 # nodes are built in _init(); panel visible by default
##     hud.update_state({             # pass any subset of the keys; omitted keys keep their
##         "scene_name": "Sunlit Cove Beach",   # previous (or Bevy default) value
##         "caustics": true, "bayer": true, "ambient": true,
##         "world_fx": true, "cycle": true,
##         "clock_label": "12:00", "scale": 2,
##     })
##     hud.toggle_visible()           # Bevy's `H` toggle
##
## All strings are produced here (`format_text`) so tests can assert them; the helpers
## `scene_display_name`, `tab_cycle_scene` and `clock_label_from_time` mirror the Rust
## source (`WaterSceneKind::display_name` / `toggled`, `SkyState::clock_label`) for the
## integrator. Details and source line references: godot/docs/research/05b-hud.md.

const VIEW_WIDTH := 480
const VIEW_HEIGHT := 270

## Above the post-process layer (scenes/main.tscn: PostFX = CanvasLayer 70).
const HUD_LAYER := 100

## Layout, from src/hud.rs::setup_hud (Node { bottom: 10, left: 10, right: 10, max_width: 780,
## padding: axes(10, 5), border: all(1), border_radius: 4 }).
const PANEL_MARGIN := 10
const PANEL_MAX_WIDTH := 780
const PANEL_PADDING_X := 10
const PANEL_PADDING_Y := 5
const PANEL_BORDER := 1
const PANEL_RADIUS := 4
const FONT_SIZE := 12

## Colours, from src/hud.rs:49-58 (sRGB, exactly the Bevy values).
const BG_COLOR := Color(0.02, 0.07, 0.12, 0.78)
const BORDER_COLOR := Color(0.38, 0.86, 0.84, 0.35)
const TEXT_COLOR := Color(0.92, 0.99, 0.98, 0.95)

## Placeholder shown before the first update_state(), as in Bevy's Text::new("Initializing...").
const INITIAL_TEXT := "Initializing..."

## WaterSceneKind::display_name (src/water.rs:120-129), keyed by the scene id.
const SCENE_DISPLAY_NAMES := {
	"cenote": "Emerald Cenote",
	"river": "Emerald Gorge River",
	"beach": "Sunlit Cove Beach",
	"pond": "Stillwater Pond",
	"swamp": "Gloamfen Swamp",
	"ocean": "Open Ocean",
}

## WaterSceneKind::toggled (src/water.rs:107-118): the Tab cycle stays on the original three
## scenes; Pond / Swamp / Ocean are selected with keys 1-6 only and Tab returns to Cenote.
const TAB_CYCLE := {
	"cenote": "river",
	"river": "beach",
	"beach": "cenote",
	"pond": "cenote",
	"swamp": "cenote",
	"ocean": "cenote",
}

## Bevy defaults for the same runtime (src/water.rs:36,74-83; src/world_fx.rs:224-239;
## src/sky_pass.rs:59-72; WaterSceneKind::default() == Beach).
const DEFAULT_STATE := {
	"scene_name": "Sunlit Cove Beach",
	"caustics": true,
	"bayer": true,
	"ambient": true,
	"world_fx": true,
	"cycle": true,
	"clock_label": "12:00",
	"scale": 2,
}

const BOOL_KEYS := ["caustics", "bayer", "ambient", "world_fx", "cycle"]

## The panel (PanelContainer) and its Label; built in _init().
var panel: PanelContainer
var label: Label
## The merged state last passed to update_state(); starts at DEFAULT_STATE.
var state: Dictionary = DEFAULT_STATE.duplicate()

var _hud_visible := true
var _panel_style: StyleBoxFlat


func _init() -> void:
	layer = HUD_LAYER
	_build()


## Builds the panel tree. Done in _init so `panel` / `label` exist right after GameHud.new().
func _build() -> void:
	_panel_style = StyleBoxFlat.new()
	_panel_style.bg_color = BG_COLOR
	_panel_style.border_color = BORDER_COLOR
	_panel_style.set_border_width_all(PANEL_BORDER)
	_panel_style.set_corner_radius_all(PANEL_RADIUS)
	# Bevy's padding sits inside the 1 px border; Godot's StyleBox content margins are measured
	# from the outer edge, so add the border width to match (content inset 11 x 6 px).
	_panel_style.content_margin_left = PANEL_PADDING_X + PANEL_BORDER
	_panel_style.content_margin_right = PANEL_PADDING_X + PANEL_BORDER
	_panel_style.content_margin_top = PANEL_PADDING_Y + PANEL_BORDER
	_panel_style.content_margin_bottom = PANEL_PADDING_Y + PANEL_BORDER

	panel = PanelContainer.new()
	panel.name = "HudPanel"
	panel.add_theme_stylebox_override("panel", _panel_style)
	# Absolute, bottom = 10, left = 10, right = 10: bottom-wide anchors + 10 px offsets, height
	# from content, growing upward (Bevy's auto height anchored at the bottom).
	panel.anchor_left = 0.0
	panel.anchor_top = 1.0
	panel.anchor_right = 1.0
	panel.anchor_bottom = 1.0
	panel.offset_left = PANEL_MARGIN
	panel.offset_top = -PANEL_MARGIN
	panel.offset_right = -PANEL_MARGIN
	panel.offset_bottom = -PANEL_MARGIN
	panel.grow_horizontal = Control.GROW_DIRECTION_BOTH
	panel.grow_vertical = Control.GROW_DIRECTION_BEGIN
	# The game uses left/right clicks for water ripples; the HUD must never eat them
	# (Bevy UiNode without Interaction picking does not block pointer input).
	panel.mouse_filter = Control.MOUSE_FILTER_IGNORE
	panel.visible = _hud_visible

	label = Label.new()
	label.name = "HudLabel"
	label.text = INITIAL_TEXT
	# Bevy Text wraps at word boundaries; AUTOWRAP_WORD_SMART additionally breaks a word that
	# is wider than the panel instead of letting it overflow the 480 px view.
	label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	label.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	label.size_flags_vertical = Control.SIZE_SHRINK_BEGIN
	label.add_theme_font_size_override("font_size", FONT_SIZE)
	label.add_theme_color_override("font_color", TEXT_COLOR)
	label.mouse_filter = Control.MOUSE_FILTER_IGNORE

	panel.add_child(label)
	add_child(panel)


## Merges `new_state` into the current state and refreshes the label.
##
## Keys (all optional on a later call; a key left out keeps its previous value):
##   scene_name  String  display name, e.g. "Sunlit Cove Beach" (see scene_display_name)
##   caustics    bool    `C(ON|OFF)`
##   bayer       bool    `B(ON|OFF)`
##   ambient     bool    `T(ON|OFF)`
##   world_fx    bool    `F(FX ON|OFF)`
##   cycle       bool    `P(Cycle ON|OFF)`
##   clock_label String  `HH:MM` (see clock_label_from_time)
##   scale       int     `480x270 @ Nx` (the active integer pixel scale)
##
## Like Bevy's update_hud_text, the text is refreshed even while the panel is hidden, so the
## panel is already current when H is pressed again.
func update_state(new_state: Dictionary) -> void:
	for key in new_state:
		var value: Variant = new_state[key]
		if value == null:
			continue
		match key:
			"scene_name", "clock_label":
				state[key] = str(value)
			"scale":
				state[key] = int(value)
			_:
				if BOOL_KEYS.has(key):
					state[key] = bool(value)
				else:
					state[key] = value
	_refresh_text()


## Flips panel visibility, mirroring Bevy's `toggle_hud` (`H`): default visible, the toggle
## only touches the panel, never the state or the CanvasLayer.
func toggle_visible() -> void:
	set_hud_visible(not _hud_visible)


## Sets panel visibility explicitly (Bevy stores the same value in HudVisible).
func set_hud_visible(value: bool) -> void:
	_hud_visible = value
	if panel != null:
		panel.visible = value


func is_hud_visible() -> bool:
	return _hud_visible


## The label's current text (same as `label.text`).
func get_text() -> String:
	return label.text if label != null else ""


## The exact string shown for `st`, built like `src/hud.rs::update_hud_text`:
##
##   {scene_name}  |  1/2/3/4/5/6 Scene  Tab Cycle  |  WASD Wade-Swim / Space Jump-Splash /
##   Click Ripple  |  C(ON|OFF) B(ON|OFF) T(ON|OFF) R H  |  F(FX ON|OFF)  P(Cycle ON|OFF)
##   [ ] Time HH:MM  |  480x270 @ Nx
##
## (one line; the double spaces around the `|` separators are intentional and identical to
## Rust's format string). There is no Ocean- or world-FX-specific wording: the Rust
## comment at src/hud.rs:107-108 documents behaviour only, it adds no text.
static func format_text(st: Dictionary) -> String:
	var scene_name: String = str(st.get("scene_name", DEFAULT_STATE["scene_name"]))
	var base := "%s  |  1/2/3/4/5/6 Scene  Tab Cycle  |  WASD Wade-Swim / Space Jump-Splash / Click Ripple  |  C(%s) B(%s) T(%s) R H" % [
		scene_name,
		_on_off(st.get("caustics", true)),
		_on_off(st.get("bayer", true)),
		_on_off(st.get("ambient", true)),
	]
	var tail := "%dx%d @ %dx" % [VIEW_WIDTH, VIEW_HEIGHT, int(st.get("scale", 2))]
	return "%s  |  F(FX %s)  P(Cycle %s)  [ ] Time %s  |  %s" % [
		base,
		_on_off(st.get("world_fx", true)),
		_on_off(st.get("cycle", true)),
		str(st.get("clock_label", DEFAULT_STATE["clock_label"])),
		tail,
	]


## WaterSceneKind::display_name. Accepts a scene id ("beach", "cenote", ...) or an existing
## display name (returned unchanged); unknown values are returned unchanged.
static func scene_display_name(scene_id: String) -> String:
	var key := scene_id.strip_edges().to_lower()
	if SCENE_DISPLAY_NAMES.has(key):
		return SCENE_DISPLAY_NAMES[key]
	return scene_id


## WaterSceneKind::toggled — what Tab does to a scene id.
static func tab_cycle_scene(scene_id: String) -> String:
	return TAB_CYCLE.get(scene_id.strip_edges().to_lower(), "cenote")


## SkyState::clock_label (src/sky_pass.rs:139-143):
##   mins = ((time_of_day.rem_euclid(1.0) * 1440.0).round() as u32) % 1440
##   "{:02}:{:02}", mins / 60, mins % 60
static func clock_label_from_time(time_of_day: float) -> String:
	var wrapped: float = fposmod(time_of_day, 1.0)
	var mins: int = int(round(wrapped * 1440.0)) % 1440
	@warning_ignore("integer_division")
	var hours: int = mins / 60
	return "%02d:%02d" % [hours, mins % 60]


static func _on_off(flag: Variant) -> String:
	return "ON" if bool(flag) else "OFF"


func _refresh_text() -> void:
	if label == null:
		return
	var wanted := format_text(state)
	if label.text != wanted:
		label.text = wanted
