# 01 — Pixel pipeline: Bevy stack → Godot 4.8 setup

Status: research done by lead (subagent fleet was rate-limited and cancelled by user).
All Godot facts below were verified against the installed `godot 4.8.stable.arch_linux.6b1d9928d`
and the 4.8 docs (URLs inline). "Bevy ref" = the current game in this repository.

## Bevy reference (what has to be reproduced)

| Aspect | Bevy ref |
|---|---|
| Virtual canvas | 480×270 (`src/water.rs:28-29`), SIM grid 240×135 |
| Window | 960×540 at start (`DEFAULT_PIXEL_SCALE = 2`, `src/app.rs`), resizable; nearest default (`ImagePlugin::default_nearest`) |
| Scaling | integer scale 1..N, auto-fit, `+`/`-`/`0` keys (`src/water.rs::update_integer_pixel_scale`, `LOCK_INTEGER_SCALING = true`) |
| Camera | `Camera2d` with `Hdr`, `Tonemapping::KhronosPbrNeutral`, `DebandDither::Enabled`, `Bloom { intensity: 0.30, low_frequency_boost: 0.40, curvature: 0.55, high_pass_frequency: 0.90, prefilter.threshold: 1.02, threshold_softness: 0.28, additive, max_mip: 512 }` (`src/app.rs:55-81`) |
| Shader output | linear light. Palette colours are converted sRGB→linear in-shader (`srgb_to_linear_ch` / `srgb_rgb` in `water_pixel.wesl`); foam/crest/sparkle deliberately output 1.4× / 1.2× / 2.2× to catch bloom (`water_pixel.wesl:1741-1748`) |
| Textures | `scene_tex` = 480×270 RGBA8 **sRGB** (painted terrain/land); `meta_tex`, `sim_tex`, `flow_tex`, `world_tex` = linear data (RGBA8 Unorm); `sky_tex` 512×256; `cloud_tex` atlas; all nearest |

## Verified Godot 4.8 facts

- Settings names (enumerated from `ProjectSettings.get_property_list()` on 4.8):
  - `display/window/stretch/mode` = `viewport` (docs: pixel-art recommendation)
  - `display/window/stretch/aspect` = `keep`
  - `display/window/stretch/scale_mode` = `integer` (exists since 4.2)
  - `rendering/textures/canvas_textures/default_texture_filter` = `0` (Nearest; default is 1 = Linear)
  - `rendering/viewport/hdr_2d` = `true`
  - `rendering/anti_aliasing/quality/msaa_2d` = `0`
  - `rendering/2d/snap/snap_2d_transforms_to_pixel` / `snap_2d_vertices_to_pixel` = false (we render at native 480×270; snapping is handled by the fixed grid, no need)
- `Viewport.use_hdr_2d` (4.8 docs): "2D rendering will use a high dynamic range (HDR) RGBA16 format framebuffer. Additionally, 2D rendering will be performed on linear values and will be converted using the appropriate transfer function immediately before blitting to the screen". Values are not clamped to 0..1. Perfect match for the Bevy HDR 2D camera.
  - **`source_color` is required** on colour sampler uniforms when HDR 2D is on, otherwise textures look washed out (4.8 docs, "Using glow in 2D"). Data textures (meta/sim/flow/world) must NOT have `source_color`.
  - Alpha blending changes in linear space (low-alpha sprites become more visible). Re-check every alpha-blended overlay visually; this is also true in Bevy (linear HDR) so parity should hold.
- `get_viewport().get_texture().get_image()` on an HDR 2D viewport returns a **linear-encoded** image (verified by test: `ColorRect(Color(0.2,0.5,0.2))` saved as PNG pixel `(8,55,8)` ≈ linear 0.2). For screenshot comparison with Bevy's sRGB screenshots, apply linear→sRGB in the comparison script (or capture the composited window).
- Tonemappers available in `Environment`: Linear, Reinhard, Filmic, ACES, AgX — **no Khronos PBR Neutral**.
- 2D glow: `Environment.background_mode = BG_CANVAS`, `glow_hdr_threshold` lowered, CanvasLayer/master layer limits to exclude UI; requires Forward+ or Mobile renderer + HDR 2D for best results (4.8 docs "Using glow in 2D").
- Docs: [Multiple resolutions](https://docs.godotengine.org/en/4.8/tutorials/rendering/multiple_resolutions.html), [Viewport](https://docs.godotengine.org/en/4.8/classes/class_viewport.html), [Environment](https://docs.godotengine.org/en/4.8/classes/class_environment.html), [Environment and post-processing](https://docs.godotengine.org/en/4.8/tutorials/3d/environment_and_post_processing.html).

## Recommended pipeline

- Root viewport is the 480×270 game canvas: stretch `viewport` + `keep` + `integer`, base size 480×270, window override 960×540, nearest default, HDR 2D on. No SubViewport needed for the world (keeps coordinates/mouse trivial); offscreen passes (sky, cloud shadow, shadow mask) use their own SubViewports.
- All world shaders output **linear** color exactly like the Bevy shaders do (palette conversion helpers are ported unchanged). `scene_tex` gets `source_color`; data textures do not.
- **Post chain (final, on a top CanvasLayer):**
  1. World renders into the HDR 2D buffer (values >1 preserved).
  2. A full-screen `canvas_item` post shader samples the HDR screen texture (`uniform sampler2D screen_tex : hint_screen_texture, filter_linear_mipmap, repeat_disable;` — **needs verification that screen_texture preserves values >1 with HDR 2D and that mip sampling works**; fallback: render the world into an HDR `SubViewport` and feed its `ViewportTexture` to the post quad).
  3. Bloom: threshold 1.02, soft knee 0.28, ~6 mip levels with weights approximating Bevy's `Bloom`; then additive at intensity 0.30.
  4. Khronos PBR Neutral tonemap (exact formula ported from the Khronos spec / Bevy's implementation) — this is the only way to match the Bevy grading, since Godot has no PBR Neutral tonemapper.
  5. Optional 1-LSB dither (Bevy had `DebandDither`).
  6. Output linear → engine applies sRGB transfer at blit.
- HUD goes on its own CanvasLayer **above** the post layer so text is not bloomed/tonemapped.
- Note: the post shader is part of the same research risk list as the water shader (screen mips, HDR screen texture). If `hint_screen_texture` turns out to be SDR-clamped, switch to an HDR SubViewport for the world, which is otherwise equivalent.

## Window / scaling / input

- `display/window/size/viewport_width=480`, `viewport_height=270`, `window_width_override=960`, `window_height_override=540`, resizable.
- Stretch mode `viewport` gives exact 480×270 render and 1:1 mouse/input coordinates in view space (standard Godot behavior; confirm in Phase 1).
- Reproduce Bevy `+`/`-`/`0` scale keys by resizing the window to `480*s × 270*s` (integer) and auto-fit on startup (`min(screen_w/480, screen_h/270)`), matching `update_integer_pixel_scale`.
- Bevy HUD is UI in view pixel space (font 12 px, panel at bottom, see `src/hud.rs`), so it lives in the 480×270 canvas — in Godot put it on a CanvasLayer and use font sizes in 480×270 pixels so it upscales with the world exactly like Bevy.

## Open questions / Phase 1 checks

1. Does `hint_screen_texture` in HDR 2D keep values > 1, and does its mip chain exist (`filter_linear_mipmap`) in Godot 4.8?
2. Exact bloom match: Godot glow vs custom mip-chain bloom; start with custom post shader above, compare against a Bevy capture.
3. GDExtension needs `.godot/extension_list.cfg` (generated by `--import`) in a fresh checkout; see memo 04.
