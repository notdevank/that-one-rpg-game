# 05b — HUD port: source map, API, verification, hotkey reference

Status: implemented and verified. Files (all owned by the HUD port):

| File | Role |
|---|---|
| `godot/scripts/hud.gd` | `class_name GameHud extends CanvasLayer` — builds the bottom panel in code, formats the line, toggles visibility. No input handling, no game-state reads. |
| `godot/tests/test_hud.gd` | Headless SceneTree test (`godot --headless --path godot --script tests/test_hud.gd`), 90 checks, exit 0/1. |
| `godot/docs/research/05b-hud.md` | This file. |

No `.tscn` was needed; the nodes are created in `_init()`. Original Bevy files were not modified.

## 1. Source of truth (Bevy)

`src/hud.rs` (`HudPlugin`; installed in `src/app.rs:15,56`):

- `setup_hud` (lines 35–61): one `Node` — `position_type: Absolute`, `bottom/left/right: 10 px`,
  `max_width: 780 px`, `padding: axes(10, 5)`, `border: all(1)`, `border_radius: 4`,
  `BackgroundColor srgba(0.02,0.07,0.12,0.78)`, `BorderColor srgba(0.38,0.86,0.84,0.35)`; child
  `Text::new("Initializing...")`, font size 12 px, default Bevy font, colour
  `srgba(0.92,0.99,0.98,0.95)`.
- `toggle_hud` (lines 63–78): `H` (`just_pressed`) flips `HudVisible` and sets the panel's
  `Visibility::Visible/Hidden`. `HudVisible` defaults to **true** (lines 20–27). Only the panel is
  hidden; the label keeps its text.
- `update_hud_text` (lines 80–115). Inputs: `WaterConfig.caustics_enabled`,
  `bayer_dither_enabled`, `ambient_enabled`; `WaterSim.scene_kind.display_name()`;
  `WaterScaleState.active_scale`; `WorldFxConfig.enabled`; `SkyState.auto_cycle` and
  `SkyState.clock_label()`; constants `VIEW_WIDTH = 480`, `VIEW_HEIGHT = 270` (`src/water.rs:28-29`).
  While hidden it returns early (skips the text update).

Exact templates (note the **double spaces** around every `|`; the line is one long string that
wraps in the UI):

```
base = "{scene_name}  |  1/2/3/4/5/6 Scene  Tab Cycle  |  WASD Wade-Swim / Space Jump-Splash / Click Ripple  |  C({caustics}) B({bayer}) T({ambient}) R H"
tail = "{vw}x{vh} @ {s}x"
text = "{base}  |  F(FX {world_fx})  P(Cycle {cycle})  [ ] Time {clock_label}  |  {tail}"
```

with `ON`/`OFF` for the five flags. Default Beach runtime (all ON, 12:00, 2x):

```
Sunlit Cove Beach  |  1/2/3/4/5/6 Scene  Tab Cycle  |  WASD Wade-Swim / Space Jump-Splash / Click Ripple  |  C(ON) B(ON) T(ON) R H  |  F(FX ON)  P(Cycle ON)  [ ] Time 12:00  |  480x270 @ 2x
```

`WaterSceneKind::display_name` (`src/water.rs:120-129`): `Emerald Cenote`, `Emerald Gorge River`,
`Sunlit Cove Beach`, `Stillwater Pond`, `Gloamfen Swamp`, `Open Ocean`.
`SkyState::clock_label` (`src/sky_pass.rs:139-143`):
`mins = ((time_of_day.rem_euclid(1.0) * 1440.0).round() as u32) % 1440`; `"{:02}:{:02}"`,
`mins / 60`, `mins % 60` (12:00 at 0.5, 00:00 at 0.0, 06:00 at 0.25, 18:00 at 0.75).

**No extra wording per scene.** The comment at `src/hud.rs:107-108` (Ocean's flat world field
only gets cloud shadows + haze; land scenes add shadows/AO/reflections) documents behaviour only;
`update_hud_text` prints the same template in every scene, including Open Ocean. There is no
"FX" or "Ocean" branch in the text. Godot reproduces that exactly.

Defaults of the same runtime (for the `DEFAULT_STATE`): Beach is `WaterSceneKind::default()`
(`water.rs:11615`), `DEFAULT_PIXEL_SCALE = 2` (`water.rs:36`), caustics/bayer/ambient all `true`
(`water.rs:74-83`), `WorldFxConfig.enabled = true` (`world_fx.rs:224-239`),
`SkyState { time_of_day: 0.5, auto_cycle: true, scrub_step: 0.02 }` (`sky_pass.rs:59-72`).

## 2. Godot implementation

Scene tree inside the root viewport (480×270):

```
GameHud (CanvasLayer, layer = 100)          res://scripts/hud.gd  (class_name GameHud)
└── HudPanel (PanelContainer, StyleBoxFlat) PanelContainer, bottom-wide anchors, 10 px margins
    └── HudLabel (Label)                    12 px, wraps, colour (0.92,0.99,0.98,0.95)
```

| Bevy (`src/hud.rs:35-60`) | Godot (`hud.gd`) |
|---|---|
| Canvas UI, default layer | `CanvasLayer.layer = 100` — above the PostFX layer (70, `scenes/main.tscn`), so the HUD is never bloomed/tonemapped |
| `bottom: 10`, `left: 10`, `right: 10` | `anchor_*` bottom-wide, all offsets ±10 (`PANEL_MARGIN = 10`), `grow_vertical = BEGIN` so content height grows upward |
| `max_width: 780` | Constant `PANEL_MAX_WIDTH = 780` documented; not binding in a 480 px view (panel spans 460 px). No Godot node implements the cap — the root viewport is always 480 wide |
| `padding: axes(10, 5)`, `border: all(1)` | StyleBoxFlat content margins 11 x 6 px (= padding + border, measured from the outer edge like Bevy's padding-inside-border) |
| `border_radius: 4` | `set_corner_radius_all(4)` |
| bg `srgba(0.02,0.07,0.12,0.78)` | `BG_COLOR = Color(0.02, 0.07, 0.12, 0.78)` |
| border `srgba(0.38,0.86,0.84,0.35)` | `BORDER_COLOR = Color(0.38, 0.86, 0.84, 0.35)`, `set_border_width_all(1)` |
| `TextFont { font_size: 12 px }`, colour `srgba(0.92,0.99,0.98,0.95)` | `add_theme_font_size_override("font_size", 12)`, `add_theme_color_override("font_color", TEXT_COLOR)`; default theme font (no custom font resource) |
| `Text::new("Initializing...")` | `INITIAL_TEXT = "Initializing..."` until the first `update_state()` |
| `Text` word-wraps at `max_width` | `autowrap_mode = AUTOWRAP_WORD_SMART`, label `SIZE_EXPAND_FILL` so it fills the 438 px content width |
| no `Interaction` component | `mouse_filter = MOUSE_FILTER_IGNORE` on panel and label: clicks pass through to the water |

Colour space: the root viewport is HDR 2D (`project.godot`), and the HUD is drawn on a layer above
the post pass. CanvasItem colour constants are sRGB, as in Bevy `Color::srgba`; the engine converts
them for the linear HDR buffer and applies the sRGB transfer at blit, so they appear as the same
sRGB values on screen, un-tonemapped and un-bloomed.

Measured layout (windowed capture + headless test, both in a real 480×270 viewport):

- Initial `Initializing...`: panel rect `P(10, 231) S(460, 29)`; label rect `P(21, 237) S(438, 17)`.
- Full Beach line: panel rect `P(10, 191) S(460, 69)`; label `S(438, 57)`, **3 wrapped lines**;
  bottom stays at y = 260 (270 − 10), left 10, right 470.
- Label x/y = panel x/y + 1 border + 10/5 padding → (21, panel.y + 6); label width 460 − 22 = 438.

Font note: Bevy 0.20's default font is the embedded **Fira Mono subset** (`bevy_text-0.20.1`,
`src/font.rs:163`, a monospaced face); Godot's default theme font is proportional (Noto Sans).
Both are 12 px, so glyph shapes, advance widths, and therefore exact wrap points / line count
differ slightly (Godot: 3 lines, 69 px panel). Research memo 05 already accepts this ("expect
slightly different glyphs; acceptable, or embed a pixel font later"). Staying within
`src/hud.rs`'s spec, no font file is added. If a pixel/mono face is chosen later, only
`GameHud._build()` needs the font override; layout and text stay unchanged.

No `apply_config_theme()`: Bevy's HUD colours/padding are compile-time constants in
`setup_hud`, not read from `WaterConfig` or any asset, so there is nothing config-driven to
apply. Theme overrides are set once in `_init()` and survive later theme changes on purpose.

## 3. API (`godot/scripts/hud.gd`, `class_name GameHud`)

```gdscript
const GameHud := preload("res://scripts/hud.gd")   # or the global class_name GameHud

var hud := GameHud.new()        # nodes built in _init(): hud.panel, hud.label exist at once
add_child(hud)                  # visible by default (Bevy HudVisible(true)); layer = 100
hud.update_state({...})         # merge the keys below; omitted keys keep their value
hud.toggle_visible()            # the main scene's H key: flips panel.visible
```

`update_state(s: Dictionary) -> void` — keys (all optional; merged into `state`):

| Key | Type | HUD output | Bevy source |
|---|---|---|---|
| `scene_name` | String | `{scene_name}  |  1/2/3/...` | `WaterSim.scene_kind.display_name()` |
| `caustics` | bool | `C(ON|OFF)` | `WaterConfig.caustics_enabled` |
| `bayer` | bool | `B(ON|OFF)` | `WaterConfig.bayer_dither_enabled` |
| `ambient` | bool | `T(ON|OFF)` | `WaterConfig.ambient_enabled` |
| `world_fx` | bool | `F(FX ON|OFF)` | `WorldFxConfig.enabled` |
| `cycle` | bool | `P(Cycle ON|OFF)` | `SkyState.auto_cycle` |
| `clock_label` | String (`HH:MM`) | `[ ] Time {clock_label}` | `SkyState.clock_label()` |
| `scale` | int | `480x270 @ {scale}x` | `WaterScaleState.active_scale` |

Other members:

- `format_text(st: Dictionary) -> String` (static) — the one place the line is built; missing keys
  fall back to the Bevy defaults. Use it in tests/other tools; the label always calls it.
- `toggle_visible() -> void`, `set_hud_visible(v: bool) -> void`, `is_hud_visible() -> bool` —
  panel visible state (Bevy `HudVisible` + panel `Visibility`); the CanvasLayer and label node
  stay visible, exactly like Bevy hides only the panel node.
- `get_text() -> String` — current label text.
- `scene_display_name(scene_id: String) -> String` (static) — `"beach"` → `"Sunlit Cove Beach"`
  (also accepts the six display names; unknown input is returned unchanged).
- `tab_cycle_scene(scene_id: String) -> String` (static) — `WaterSceneKind::toggled`:
  `cenote → river → beach → cenote`; `pond/swamp/ocean → cenote`.
- `clock_label_from_time(time_of_day: float) -> String` (static) — `SkyState::clock_label`
  (`fposmod(t, 1.0) * 1440`, `round`, `% 1440`; 0.5 → `"12:00"`).
- Constants: `VIEW_WIDTH`, `VIEW_HEIGHT`, `HUD_LAYER`, `PANEL_MARGIN`, `PANEL_PADDING_X/Y`,
  `PANEL_BORDER`, `PANEL_RADIUS`, `FONT_SIZE`, `BG_COLOR`, `BORDER_COLOR`, `TEXT_COLOR`,
  `INITIAL_TEXT`, `SCENE_DISPLAY_NAMES`, `TAB_CYCLE`, `DEFAULT_STATE`.
- Vars: `panel: PanelContainer`, `label: Label`, `state: Dictionary` (last merged state),
  `layer` (= 100).

Main-scene wiring (the HUD deliberately does not read input or game state):

```gdscript
# in main.gd (owned by the main-scene integrator)
var hud: GameHud          # or preload("res://scripts/hud.gd")

func _ready() -> void:
    hud = GameHud.new()
    add_child(hud)        # sits on layer 100, above PostFX (layer 70)

func _process(_delta: float) -> void:
    hud.update_state({
        "scene_name": GameHud.scene_display_name(scene_id),     # "beach" etc.
        "caustics": cfg.caustics_enabled,
        "bayer": cfg.bayer_dither_enabled,
        "ambient": cfg.ambient_enabled,
        "world_fx": fx.enabled,
        "cycle": sky.auto_cycle,
        "clock_label": GameHud.clock_label_from_time(sky.time_of_day),
        "scale": ScaleController.current_scale(get_window()),   # int 1..
    })

func _unhandled_input(event: InputEvent) -> void:
    if event is InputEventKey and event.pressed and not event.echo and event.keycode == KEY_H:
        hud.toggle_visible()                                    # Bevy `H`
```

Calling `update_state` every frame is cheap: `state` is merged and the Label is only written when
the resulting string changes. Calling it once with the initial state is enough for a Beach boot
(defaults match the Bevy fresh runtime).

## 4. Hotkey reference — fixed water scenes (`src/*.rs`)

These are the Bevy bindings the **main-scene integrator** must wire (Godot `InputEventKey`,
`event.pressed and not event.echo` for "just pressed"; `Input.is_key_pressed` for held keys).
All of these live in the fixed-scene runtime (`app.rs` installs `HudPlugin`, water hotkeys,
world-FX hotkeys, player and pointer systems); the HUD script itself handles none of them.

### Scene selection and toggles (`WaterConfig` / HUD state)

| Key | Effect | Source |
|---|---|---|
| `1` | Scene `Emerald Cenote` (`Digit1`) | `water.rs:10715-10716`, name `water.rs:124` |
| `2` | Scene `Emerald Gorge River` | `water.rs:10717-10718`, `125` |
| `3` | Scene `Sunlit Cove Beach` | `water.rs:10719-10720`, `126` |
| `4` | Scene `Stillwater Pond` | `water.rs:10721-10722`, `127` |
| `5` | Scene `Gloamfen Swamp` | `water.rs:10723-10724`, `128` |
| `6` | Scene `Open Ocean` | `water.rs:10725-10726`, `129` |
| `Tab` | Next scene via `WaterSceneKind::toggled`: cenote→river→beach→cenote; pond/swamp/ocean→cenote | `water.rs:10727-10728`, `107-118` |
| `C` | Toggle caustics → `C(ON/OFF)` | `water.rs:10740-10742` |
| `B` | Toggle Bayer dithering → `B(ON/OFF)` | `water.rs:10743-10745` |
| `T` | Toggle ambient → `T(ON/OFF)` | `water.rs:10737-10739` |
| `R` | Reset waves (`sim.reset_waves()`) | `water.rs:10746-10748` |
| `F` | Toggle world-FX overlay → `F(FX ON/OFF)` | `world_fx.rs:362-364` (default on, `224-239`) |
| `P` | Pause/resume automatic day–night cycle → `P(Cycle ON/OFF)` | `world_fx.rs:359-361` |
| `[` | Scrub time of day back by `scrub_step = 0.02`, wrapping (`rem_euclid`) | `world_fx.rs:350-352`; `sky_pass.rs:46,65` |
| `]` | Scrub time of day forward by 0.02, wrapping | `world_fx.rs:353-355` |
| `\` | Time of day = 0.5 (noon) | `world_fx.rs:356-358` |
| `H` | Toggle HUD panel visibility (default visible) | `hud.rs:63-78` |
| `+` / `=` (`Equal`, `NumpadAdd`) | Integer pixel scale +1, capped at 8 (`manual_scale = active+1`) | `water.rs:10749-10752` |
| `-` (`Minus`, `NumpadSubtract`) | Integer pixel scale −1, floor 1 | `water.rs:10753-10756` |
| `0` (`Digit0`) | Clear manual scale → auto-fit (largest integer scale that fits the window) | `water.rs:10757-10759` |

Scene switches also set the window title (`water.rs:10729-10734`, `window_title` at `131-139`).
Scale algorithm: `update_integer_pixel_scale` (`water.rs:10762-10797`):
`max_fit_int = max(1, min(phys_w / 480, phys_h / 270))`; with `lock_integer_scaling = true`
(`water.rs:38`) the manual scale is clamped to `[1, max_fit_int]`, else `manual.unwrap_or(max_fit)`;
`active_scale` (the number on the HUD) is the result, and the canvas is scaled by
`active_scale / scale_factor`. In the Godot port that is `ScaleController.current_scale(window)`
(engine integer stretch of the 480×270 viewport); note the current scaffold cap is `MAX_SCALE = 4`
vs Bevy's 8 (`scripts/scale_controller.gd`), and `ScaleController` also accepts `Numpad0` which
Bevy's `Digit0` does not — those are the scale controller's concerns, the HUD only prints `scale`.

### Player and pointer input

| Input | Effect | Source |
|---|---|---|
| `W`/`A`/`S`/`D` or arrow keys (held) | Walk; 8-way, vector normalised; facing = dominant axis (left/right vs up/down) | `player.rs:377-405` |
| `Shift` (left or right, held) | Sprint: speed 104 vs walk 68 px/s; water speed multiplied by `water_speed_mult(posture, depth)` (swim ×0.68) | `player.rs:407-412` |
| `Space` (press) | Jump/hop when `jump_z <= 0.01`; initial jump velocity 78 (48 when swimming); splash on landing | `player.rs:496-499` |
| Left click (press, in water) | Ripple disturbance at cursor: radius `CLICK_SPLASH_RADIUS = 3.8`, strength `-2.6`; 10 splash particles (speed 48, ring_scale 1.0), fish startle 58 | `water.rs:10838-10849, 66-67`; `10826-10831` |
| Left hold + move (drag) | Wake segment between cursor SIM cells: radius `DRAG_WAKE_RADIUS = 2.6`, strength `-0.98`, fish startle 40 | `water.rs:10850-10865, 70-71` |
| Left drag over open water | Drag-spray particles every 6 px of cursor travel (particle tracker) | `particles.rs:3989-4020` |
| Right click (press) | Heavy splash: radius `HEAVY_SPLASH_RADIUS = 6.2`, strength `-4.6`; 18 particles (speed 68, ring_scale 1.5), fish startle 86 | `water.rs:10869-10883, 68-69` |
| Touch tap / touch drag | Same click ripple (10 particles) / wake segment as left click / drag | `water.rs:10885-10918` |

Pointer coordinates are mapped from the window through the camera and the canvas transform into
the 480×270 view, then through `view_to_sim` (`water.rs:10799-10831`); the HUD ignores the mouse
so it never blocks these. In Godot under `stretch/mode = "viewport"` mouse event positions already
arrive in 480×270 coordinates.

### Not in the fixed scenes (smooth-terrain runtime — do NOT wire these in the water game)

`smooth_terrain/runtime.rs::smooth_hotkeys` (`1755-1920` and `2242-2270`) reuses the same keys
differently and adds its own: `N` next curated seed, `C` open seed prompt (digits/Backspace/
Enter/Esc type a seed), `R` random seed, `B` next biome, `V` grass ground, `H` hide HUD, `T` mood,
`J` clouds, `O` fireflies, `F` relief overlay, wheel zoom, MMB reset zoom, plus the seed prompt's
own key set (`1713-1732, 1781-1790`). These belong to the terrain phase; the Beach slice must not
bind `C/R/B/T/F/H` to them.

## 5. Smooth-terrain HUD — noted only, not ported

`src/smooth_terrain/runtime.rs` has a second, separate HUD (`SmoothHud`, `spawn_hud` 1639-1665,
`update_hud` 2917-3000, `H` toggle 1837-1841): bottom-left, `left/bottom: 8`, `max_width: 640`,
padding 9×5, border 1, radius 4, bg `0.03,0.045,0.06,0.74`, border `0.74,0.86,0.60,0.38`, text
`0.94,0.97,0.90,0.96`, font 11 px. It prints up to 5 lines throttled to 0.12 s:
line 1 `Seed … | Tile (x, y) | <biome> | z …px · tier … | Water: … | Zoom …× | … tiles | … FPS`,
line 2 the smooth controls legend (WASD/Arrows, Shift, Space, Wheel, MMB, N, C, R, B, V, H),
line 3 `Ground … · Time HH:MM · Cycle … · [ ] scrub · \ noon · P pause · T mood · J clouds · O
fireflies · F relief …`, line 4 `cfg.hud_summary()`, line 5 weather `hud_text()`. Out of scope for
the fixed-scene port (terrain phase); recorded here so no one mistakes it for the main HUD.

## 6. Verification

Headless test (`godot/tests/test_hud.gd`, `extends SceneTree`, exit 0/1):

```
$ godot --headless --path godot --script res://tests/test_hud.gd
...
  ok   Ocean line == the same template with 'Open Ocean' (no extra world-FX wording)
[2] HUD in the scene tree (480x270 view)
     root visible rect: (480.0, 270.0)
...
     initial panel rect: [P: (10.0, 231.0), S: (460.0, 29.0)] | label rect: [P: (21.0, 237.0), S: (438.0, 17.0)]
...
     Beach panel rect: [P: (10.0, 191.0), S: (460.0, 69.0)] | label rect: [P: (21.0, 197.0), S: (438.0, 57.0)] | lines: 3
...
HUD TEST: 90 passed, 0 failed
[exit 0]
```

(`--script tests/test_hud.gd` from the repo root and from inside `godot/` both give the same
result; the project's own `project.godot` was available, so no temp project was needed.)

The test checks: class_name/CanvasLayer/layer 100; initial `Initializing...` text and default
state; the static helpers (six scene names, Tab cycle, clock labels incl. wrap/negative/rounding
to midnight); `format_text({})` defaults; the exact Beach all-ON string (hard-coded literal from
`hud.rs` + an independent re-implementation of the Rust templates); caustics OFF, bayer/ambient
OFF, FX/Cycle OFF, partial merges, Ocean 06:00 @ 4x, the four other scene names, no-op on
identical updates; the style (bg/border colours, 1 px border, radius 4, content inset 11×6,
font size 12, text colour, wrapping, expand flag, mouse ignore); the 480×270 layout (left 10,
right 470, bottom 260, width 460, label at (21, top+6) width 438, grows upward to 69 px / 3
lines with the long line, still fits the view); the `H` toggle semantics (hides only the panel,
CanvasLayer/label node stay visible, text keeps updating while hidden and the shown panel is
current, second toggle shows again, `set_hud_visible`).

Windowed capture (temp project `/tmp/hud_capture`, copy of `hud.gd`, 480×270 viewport + integer
scale, Forward+): `/tmp/hud_capture_480x270.png` — `capture size (480, 270) panel rect
[P: (10.0, 191.0), S: (460.0, 69.0)] label lines 3`, visually a translucent dark-blue rounded
bottom panel with a 1 px teal border and the three-line Beach line in light text. The panel is
bottom-anchored at y = 260, flush with the 10 px margins. (Captured from the temp copy, not from
the project's `main.tscn`, which is owned by the main-scene integrator.)

## 7. Notes / known differences from Bevy

- **Font glyphs and wrap points** differ (Fira Mono 12 px vs Godot default proportional 12 px) —
  panel height is 69 px / 3 lines here; see section 2. Layout geometry, margins, colours, border,
  radius, padding and font size are exact.
- **Hidden HUD text**: Bevy's `update_hud_text` returns early while hidden, so after re-showing,
  the label shows the text from the last visible frame until the next Update. The Godot HUD keeps
  the label current while hidden (no visible difference, removes a one-frame stale flash and makes
  the test of toggle + state deterministic). Visibility semantics are otherwise identical.
- **`max_width: 780`**: no effect at 480 px; if the HUD is ever used in a wider viewport it will
  span the full width minus 20 px (a cap could be added on the panel then).
- **H key**: not handled inside `GameHud`; the main scene calls `toggle_visible()` on `KEY_H`
  press (no echo), as with every other key in section 4.
- **B / C / R / T / F / H** mean different things in the smooth-terrain runtime (section 4, last
  table); the fixed-scene meanings above are the ones for the Beach slice.
- **Scale display**: the HUD prints exactly the `scale` int it is given; it is the integrator's
  job to pass `ScaleController.current_scale(window)` (Bevy `active_scale`, default 2).
- Smooth-terrain HUD is not ported (section 5).
