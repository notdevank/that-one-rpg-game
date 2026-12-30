extends SceneTree
## Headless test for the Bevy HUD port (scripts/hud.gd, source src/hud.rs).
##
## Run from the repository root:
##     godot --headless --path godot --script res://tests/test_hud.gd
## (or from inside godot/:  godot --headless --script tests/test_hud.gd)
## Exit code 0 = every check passed, 1 = at least one failed.
##
## Covers: the exact label text for the Beach sample (derived from hud.rs::update_hud_text),
## caustics / bayer / ambient / FX / cycle on+off and partial state merges, the H the toggle,
## the initial "Initializing..." text and Bevy defaults, the HUD layer, colours/border/radius/
## font size, and the layout in the 480x270 view (bottom panel, 10 px left/right/bottom
## margins, 460 px wide, wrapped text, content inset 11 x 6 px).
##
## The expected strings here are built independently from the Rust format! templates
## (see `_rust_expected`), NOT by calling GameHud.format_text.

const HUD_SCRIPT := preload("res://scripts/hud.gd")

# Full expected line for the default Beach runtime (all toggles ON, noon, scale 2), copied
# verbatim from src/hud.rs:97-114 with WaterSceneKind::display_name("beach") and default
# SkyState.clock_label() == "12:00".
const BEACH_ALL_ON := "Sunlit Cove Beach  |  1/2/3/4/5/6 Scene  Tab Cycle  |  WASD Wade-Swim / Space Jump-Splash / Click Ripple  |  C(ON) B(ON) T(ON) R H  |  F(FX ON)  P(Cycle ON)  [ ] Time 12:00  |  480x270 @ 2x"

const EXPECTED_RECT := Rect2(10, 0, 460, 0)  # x/width only; y/height depend on wrapped lines

var _passed := 0
var _failed := 0


func _initialize() -> void:
	await _run()
	print("HUD TEST: %d passed, %d failed" % [_passed, _failed])
	quit(1 if _failed > 0 else 0)


func _check(cond: bool, label: String) -> void:
	if cond:
		_passed += 1
		print("  ok   ", label)
	else:
		_failed += 1
		push_error("FAIL: " + label)
		print("  FAIL ", label)


func _near(a: float, b: float, eps: float = 0.01) -> bool:
	return absf(a - b) <= eps


## Independent re-implementation of src/hud.rs::update_hud_text's format! templates.
func _rust_expected(scene_name: String, caustics: bool, bayer: bool, ambient: bool,
		world_fx: bool, cycle: bool, clock: String, scale: int) -> String:
	var caustics_s := "ON" if caustics else "OFF"
	var bayer_s := "ON" if bayer else "OFF"
	var ambient_s := "ON" if ambient else "OFF"
	var world_fx_s := "ON" if world_fx else "OFF"
	var cycle_s := "ON" if cycle else "OFF"
	var base := "%s  |  1/2/3/4/5/6 Scene  Tab Cycle  |  WASD Wade-Swim / Space Jump-Splash / Click Ripple  |  C(%s) B(%s) T(%s) R H" % [
		scene_name, caustics_s, bayer_s, ambient_s]
	var tail := "480x270 @ %dx" % scale
	return "%s  |  F(FX %s)  P(Cycle %s)  [ ] Time %s  |  %s" % [
		base, world_fx_s, cycle_s, clock, tail]


func _run() -> void:
	_test_static_helpers()
	await _test_hud_in_tree()


# --- 1. pure formatting helpers ------------------------------------------------
func _test_static_helpers() -> void:
	print("[1] formatting helpers (no scene tree needed)")

	# The literal from hud.rs is the source of truth for the default Beach runtime.
	_check(_rust_expected("Sunlit Cove Beach", true, true, true, true, true, "12:00", 2) == BEACH_ALL_ON,
		"independent Rust-template builder reproduces the literal Beach line")

	var hud: CanvasLayer = HUD_SCRIPT.new()
	_check(hud is CanvasLayer, "GameHud extends CanvasLayer")
	_check(hud.get_script() == HUD_SCRIPT, "script is res://scripts/hud.gd")
	var gname: StringName = (hud.get_script() as Script).get_global_name()
	_check(gname == &"GameHud", "class_name is GameHud (got %s)" % str(gname))
	_check(int(hud.layer) == 100, "layer == 100 (above PostFX layer 70), got %d" % int(hud.layer))

	# format_text on a bare dict fills Bevy defaults.
	_check(HUD_SCRIPT.format_text({}) == BEACH_ALL_ON, "format_text({}) == default Beach line")
	_check(HUD_SCRIPT.format_text(HUD_SCRIPT.DEFAULT_STATE) == BEACH_ALL_ON, "format_text(DEFAULT_STATE) == Beach line")
	_check(hud.get_text() == "Initializing...", "label starts as Bevy's 'Initializing...' (got '%s')" % hud.get_text())
	_check(hud.is_hud_visible() and hud.panel.visible, "HUD visible by default (Bevy HudVisible(true))")
	_check(hud.state["scene_name"] == "Sunlit Cove Beach" and bool(hud.state["caustics"]) == true
		and bool(hud.state["bayer"]) == true and bool(hud.state["ambient"]) == true
		and bool(hud.state["world_fx"]) == true and bool(hud.state["cycle"]) == true
		and str(hud.state["clock_label"]) == "12:00" and int(hud.state["scale"]) == 2,
		"default state matches Bevy defaults (Beach, all toggles ON, 12:00, 2x)")

	# Scene names: WaterSceneKind::display_name (src/water.rs:120-129).
	var scene_expect := {
		"cenote": "Emerald Cenote", "river": "Emerald Gorge River", "beach": "Sunlit Cove Beach",
		"pond": "Stillwater Pond", "swamp": "Gloamfen Swamp", "ocean": "Open Ocean",
	}
	for id in scene_expect:
		_check(HUD_SCRIPT.scene_display_name(id) == scene_expect[id],
			"scene_display_name(%s) == %s" % [id, scene_expect[id]])
	_check(HUD_SCRIPT.scene_display_name("Open Ocean") == "Open Ocean", "scene_display_name passes a display name through")

	# Tab cycle: WaterSceneKind::toggled (src/water.rs:107-118).
	var tab_expect := {"cenote": "river", "river": "beach", "beach": "cenote",
		"pond": "cenote", "swamp": "cenote", "ocean": "cenote"}
	for id in tab_expect:
		_check(HUD_SCRIPT.tab_cycle_scene(id) == tab_expect[id],
			"tab_cycle_scene(%s) == %s" % [id, tab_expect[id]])

	# Clock: SkyState::clock_label (src/sky_pass.rs:139-143) incl. the tests at sky_pass.rs:543-551
	# and the rounding-to-midnight wrap.
	var clock_expect := [
		[0.5, "12:00"], [0.0, "00:00"], [0.75, "18:00"], [0.25, "06:00"],
		[0.5 + 12.0 / 1440.0, "12:12"], [0.52, "12:29"], [0.99999, "00:00"], [-0.25, "18:00"],
		[1.25, "06:00"],
		[0.3333, "08:00"], [0.0416667, "01:00"],
	]
	for pair in clock_expect:
		var got: String = HUD_SCRIPT.clock_label_from_time(pair[0])
		_check(got == pair[1], "clock_label_from_time(%s) == %s (got %s)" % [str(pair[0]), pair[1], got])

	# Ocean / world-FX wording: hud.rs adds no extra wording in any scene (only a comment at
	# src/hud.rs:107-108). The line differs only by the scene display name.
	_check(HUD_SCRIPT.format_text({"scene_name": "Open Ocean"})
		== _rust_expected("Open Ocean", true, true, true, true, true, "12:00", 2),
		"Ocean line == the same template with 'Open Ocean' (no extra world-FX wording)")

	hud.free()


# --- 2. nodes, styles, layout, text, toggle -------------------------------------
func _test_hud_in_tree() -> void:
	print("[2] HUD in the scene tree (480x270 view)")
	var win: Window = get_root()
	var vp: Vector2 = win.get_visible_rect().size
	print("     root visible rect: %s" % str(vp))
	# The project is configured 480x270; if a temp project is used make sure it matches.
	if not (_near(vp.x, 480.0) and _near(vp.y, 270.0)):
		_failed += 1
		push_error("FAIL: root visible rect must be 480x270 to check the layout (got %s)" % str(vp))
		return

	var hud: CanvasLayer = HUD_SCRIPT.new()
	win.add_child(hud)
	await process_frame
	await process_frame

	var panel: PanelContainer = hud.panel
	var label: Label = hud.label
	_check(panel != null and panel.is_inside_tree(), "panel exists and is in the tree")
	_check(label != null and label.is_inside_tree(), "label exists and is in the tree")
	_check(panel is PanelContainer, "panel is a PanelContainer")
	_check(label is Label, "label is a Label")
	_check(panel.get_parent() == hud and label.get_parent() == panel, "tree: GameHud -> PanelContainer -> Label")
	_check(panel.name == "HudPanel" and label.name == "HudLabel", "node names HudPanel / HudLabel")

	# --- style, from src/hud.rs:35-60 ---
	var sb := panel.get_theme_stylebox("panel") as StyleBoxFlat
	_check(sb != null, "panel uses a StyleBoxFlat override")
	if sb != null:
		_check(sb.bg_color.is_equal_approx(Color(0.02, 0.07, 0.12, 0.78)), "bg color 0.02,0.07,0.12,0.78 (got %s)" % str(sb.bg_color))
		_check(sb.border_color.is_equal_approx(Color(0.38, 0.86, 0.84, 0.35)), "border color 0.38,0.86,0.84,0.35 (got %s)" % str(sb.border_color))
		_check(sb.border_width_left == 1 and sb.border_width_right == 1
			and sb.border_width_top == 1 and sb.border_width_bottom == 1, "1 px border on all sides")
		_check(sb.corner_radius_top_left == 4 and sb.corner_radius_top_right == 4
			and sb.corner_radius_bottom_left == 4 and sb.corner_radius_bottom_right == 4, "corner radius 4 on all corners")
		_check(_near(sb.content_margin_left, 11.0) and _near(sb.content_margin_right, 11.0)
			and _near(sb.content_margin_top, 6.0) and _near(sb.content_margin_bottom, 6.0),
			"content inset 11x6 px (Bevy 1 px border + 10x5 padding), got %.0f,%.0f,%.0f,%.0f" % [
				sb.content_margin_left, sb.content_margin_top, sb.content_margin_right, sb.content_margin_bottom])
	_check(label.get_theme_font_size("font_size") == 12, "label font size 12 px (got %d)" % label.get_theme_font_size("font_size"))
	_check(label.get_theme_color("font_color").is_equal_approx(Color(0.92, 0.99, 0.98, 0.95)),
		"label colour 0.92,0.99,0.98,0.95 (got %s)" % str(label.get_theme_color("font_color")))
	_check(label.autowrap_mode != TextServer.AUTOWRAP_OFF, "label wraps text inside the panel")
	_check(label.size_flags_horizontal & Control.SIZE_EXPAND_FILL != 0, "label expands to the panel content width")
	_check(panel.mouse_filter == Control.MOUSE_FILTER_IGNORE and label.mouse_filter == Control.MOUSE_FILTER_IGNORE,
		"HUD ignores the mouse (clicks reach the water, no swallowed input)")

	# --- layout before the first update (short 'Initializing...' text) ---
	var r0: Rect2 = panel.get_global_rect()
	print("     initial panel rect: %s | label rect: %s" % [str(r0), str(label.get_global_rect())])
	_check(_near(r0.position.x, 10.0), "panel left == 10 (got %.2f)" % r0.position.x)
	_check(_near(r0.size.x, 460.0), "panel width == 480 - 20 == 460 (Bevy left/right 10; max_width 780 does not bind at 480), got %.2f" % r0.size.x)
	_check(_near(r0.end.x, 470.0), "panel right == 470 (got %.2f)" % r0.end.x)
	_check(_near(r0.end.y, 260.0), "panel bottom == 270 - 10 == 260 (got %.2f)" % r0.end.y)
	_check(r0.position.y >= 0.0 and r0.size.y > 0.0, "panel has content height above the bottom margin (height %.2f)" % r0.size.y)
	_check(_near(label.global_position.x, 21.0), "label x == 10 + 1 border + 10 padding == 21 (got %.2f)" % label.global_position.x)
	_check(_near(label.global_position.y, r0.position.y + 6.0), "label y == panel top + 1 border + 5 padding (got %.2f vs %.2f)" % [label.global_position.y, r0.position.y + 6.0])
	_check(_near(label.size.x, 438.0), "label width == 460 - 2*11 == 438 (got %.2f)" % label.size.x)

	# --- full Beach state: exact text + wrapped layout ---
	hud.update_state({
		"scene_name": "Sunlit Cove Beach",
		"caustics": true, "bayer": true, "ambient": true,
		"world_fx": true, "cycle": true,
		"clock_label": "12:00", "scale": 2,
	})
	await process_frame
	await process_frame
	_check(label.text == BEACH_ALL_ON, "Beach all-ON label text equals the hud.rs string")
	if label.text != BEACH_ALL_ON:
		print("     got:      %s" % label.text)
		print("     expected: %s" % BEACH_ALL_ON)
	_check(hud.get_text() == BEACH_ALL_ON, "get_text() returns the label text")
	var r1: Rect2 = panel.get_global_rect()
	print("     Beach panel rect: %s | label rect: %s | lines: %d" % [str(r1), str(label.get_global_rect()), label.get_line_count()])
	_check(_near(r1.position.x, 10.0) and _near(r1.size.x, 460.0) and _near(r1.end.x, 470.0), "panel still spans x 10..470 with the long line")
	_check(_near(r1.end.y, 260.0), "panel still bottom-anchored at 260 with the long line (got %.2f)" % r1.end.y)
	_check(r1.position.y >= 0.0 and r1.size.y <= 260.0, "panel fits vertically inside the 480x270 view (top %.2f, height %.2f)" % [r1.position.y, r1.size.y])
	_check(r1.size.y > r0.size.y, "panel grew upward to fit the wrapped text (%.2f > %.2f)" % [r1.size.y, r0.size.y])
	_check(label.get_line_count() >= 2, "long HUD line wraps to >= 2 lines at 438 px (got %d lines)" % label.get_line_count())
	_check(_near(label.size.x, 438.0), "wrapped label width still 438 (got %.2f)" % label.size.x)

	# --- text for the toggles on/off and partial merges ---
	# caustics OFF only
	hud.update_state({"caustics": false})
	_check(label.text == _rust_expected("Sunlit Cove Beach", false, true, true, true, true, "12:00", 2),
		"caustics OFF -> C(OFF) B(ON) T(ON) ... (got '%s')" % label.text)
	# bayer + ambient OFF
	hud.update_state({"bayer": false, "ambient": false})
	_check(label.text == _rust_expected("Sunlit Cove Beach", false, false, false, true, true, "12:00", 2),
		"bayer/ambient OFF -> C(OFF) B(OFF) T(OFF) (got '%s')" % label.text)
	# world_fx + cycle OFF, partial update keeps scene/clock/scale
	hud.update_state({"world_fx": false, "cycle": false})
	_check(label.text == _rust_expected("Sunlit Cove Beach", false, false, false, false, false, "12:00", 2),
		"FX/Cycle OFF -> F(FX OFF)  P(Cycle OFF) (got '%s')" % label.text)
	# back to the all-ON Beach state, then a 4x Ocean morning state in one call
	hud.update_state({
		"scene_name": "Sunlit Cove Beach", "caustics": true, "bayer": true,
		"ambient": true, "world_fx": true, "cycle": true,
	})
	_check(label.text == BEACH_ALL_ON, "state restored to all-ON Beach after partial updates")
	hud.update_state({
		"scene_name": HUD_SCRIPT.scene_display_name("ocean"), "clock_label": HUD_SCRIPT.clock_label_from_time(0.25),
		"scale": 4, "cycle": false, "world_fx": true,
	})
	_check(label.text == _rust_expected("Open Ocean", true, true, true, true, false, "06:00", 4),
		"Ocean 06:00 @ 4x with Cycle OFF (got '%s')" % label.text)
	_check(hud.state["scene_name"] == "Open Ocean" and int(hud.state["scale"]) == 4
		and str(hud.state["clock_label"]) == "06:00" and bool(hud.state["cycle"]) == false,
		"state dict reflects the merged update")
	_check(label.text.find("480x270 @ 4x") >= 0, "scale appears as '480x270 @ 4x'")
	# Other scene names pass through the same template.
	for id in ["cenote", "river", "pond", "swamp"]:
		hud.update_state({"scene_name": HUD_SCRIPT.scene_display_name(id)})
		_check(label.text == _rust_expected(HUD_SCRIPT.scene_display_name(id), true, true, true, true, false, "06:00", 4),
			"%s line == template with '%s'" % [id, HUD_SCRIPT.scene_display_name(id)])
	# update with the same state must not change the text (cheap no-op path).
	var before := label.text
	hud.update_state({"scene_name": "Gloamfen Swamp"})
	_check(label.text == before, "repeated update with identical values leaves the text unchanged")

	# --- H toggle (Bevy toggle_hud) ---
	await process_frame
	hud.update_state({
		"scene_name": "Sunlit Cove Beach", "caustics": true, "bayer": true,
		"ambient": true, "world_fx": true, "cycle": true, "clock_label": "12:00", "scale": 2,
	})
	_check(panel.visible, "panel visible before toggle")
	hud.toggle_visible()
	_check(not panel.visible, "toggle_visible() hides the panel")
	_check(not hud.is_hud_visible(), "is_hud_visible() == false after toggle")
	_check(hud.visible, "CanvasLayer itself stays visible (only the panel is hidden, as in Bevy)")
	_check(label.visible, "label node itself stays visible (Bevy hides the panel node)")
	# While hidden the text still tracks state, so un-hiding shows the current line.
	hud.update_state({"caustics": false})
	_check(label.text == _rust_expected("Sunlit Cove Beach", false, true, true, true, true, "12:00", 2),
		"update_state while hidden refreshes the text (current when H is pressed again)")
	hud.toggle_visible()
	_check(panel.visible and hud.is_hud_visible(), "second toggle shows the panel again")
	_check(label.text == _rust_expected("Sunlit Cove Beach", false, true, true, true, true, "12:00", 2),
		"shown panel carries the latest text")
	hud.set_hud_visible(false)
	_check(not panel.visible, "set_hud_visible(false) hides")
	hud.set_hud_visible(true)
	_check(panel.visible, "set_hud_visible(true) shows")

	# --- re-anchoring: layout follows a different view size (sanity for the anchor math) ---
	hud.free()
	await process_frame
