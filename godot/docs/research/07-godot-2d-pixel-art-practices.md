# 07 — Godot 4.8 2D pixel-art practices, limits and gotchas (external + verified)

Sources: Godot 4.8 docs (stable/latest) and local verification with `/usr/bin/godot` 4.8.0.
Items marked **[verified]** were tested in `/tmp` on this machine.

## Presentation / scaling

- For pixel art: base viewport = art resolution (480×270 here), `display/window/stretch/mode =
  viewport`, `stretch/aspect = keep`, `stretch/scale_mode = integer`, window override 960×540;
  `rendering/textures/canvas_textures/default_texture_filter = 0` (Nearest). Integer mode rounds
  the scale down and letterboxes (since 4.2). Use exclusive fullscreen when shipping.
  — [Multiple resolutions](https://docs.godotengine.org/en/4.8/tutorials/rendering/multiple_resolutions.html)
- Do not enable `snap_2d_transforms_to_pixel`: we render at native 480×270 and the shader snaps
  pixels itself (same as Bevy).
- With `stretch/mode=viewport`, input events / `get_mouse_position()` come in 480×270 coordinates
  (standard Godot behaviour; confirm in the first scaffold test).
- A plain 2D project at 480×270 renders directly in a 480×270 viewport; no SubViewport is needed
  unless a pass must render to a reusable texture (sky 512×256, shadow maps).

## HDR 2D, colour, glow/tonemap

- `rendering/viewport/hdr_2d = true` (project setting) or `Viewport.use_hdr_2d = true` per
  viewport → RGBA16 HDR 2D framebuffer, **linear 2D rendering**, converted with the transfer
  function at blit. Values >1 are preserved. — [Viewport](https://docs.godotengine.org/en/4.8/classes/class_viewport.html)
- With HDR 2D, colour samplers need `source_color` or they look washed out; data textures must
  not use it. Alpha blending happens in linear space (low alpha becomes more visible) — same as
  the Bevy linear HDR camera. — [Environment & post-processing](https://docs.godotengine.org/en/4.8/tutorials/3d/environment_and_post_processing.html)
- `get_viewport().get_texture().get_image()` returns **linear** data on an HDR 2D viewport
  **[verified]**: `Color(0.2,0.5,0.2)` saved to PNG as `(8,55,8)`. Convert linear→sRGB in
  comparison scripts, or capture the blitted window.
- Godot tonemappers: Linear, Reinhard, Filmic, ACES, AgX — no Khronos PBR Neutral. Do the
  tonemap in our own final post pass to match Bevy.
- Glow in 2D: `Environment.background_mode = BG_CANVAS`, lower `glow_hdr_threshold`, exclude UI
  with CanvasLayer layer limits (`background/canvas_max_layer` / `CanvasLayer`); requires
  Forward+ or Mobile. — [Environment & post-processing](https://docs.godotengine.org/en/4.8/tutorials/3d/environment_and_post_processing.html)
- Running the actual renderer offscreen: `--display-driver headless --rendering-driver vulkan`
  exits with code 2 on this machine **[verified]**; `--headless` (dummy renderer) never draws
  **[verified: capture script hangs / no image]**. A windowed run on the session's Wayland
  display works and can capture via `get_viewport().get_texture().get_image()` **[verified]**.
  The niri compositor tiles new windows (a 960×540 window came out 950×1000) — for deterministic
  captures use a fixed-size SubViewport or a pre-arranged window, not root-viewport pixels.

## Shader language (canvas_item) — verified limits and syntax

- No `precision highp float;` statement **[verified: parse error]**; precision is fixed highp.
- Built-in constants exist (`TAU`, `PI`, …) — user `const` with those names fails **[verified:
  "Redefinition of 'TAU'"]**; rename.
- Supported and verified: `uniform sampler2D x : filter_nearest, repeat_disable;` (and
  `source_color`), `texelFetch(tex, ivec2, 0)`, `texture(tex, uv)`, `uniform vec4 arr[N]`,
  const arrays `const vec3 PAL[5] = vec3[5](...)` indexed at runtime, functions with vector /
  `mat2` / `bool` args and returns, `for` with `break`/`continue`, `while`, `mix(a,b,bool)`,
  `mix(vec,bvec)`, ternary, bitwise ops on `int`, `dFdx`, `float()`/`int()` casts, `bvec2/ivec2`.
- `fragment()` returns nothing; write `COLOR`. Early returns in the 2.5K-line WGSL fragment must
  become a `vec4 render_pixel(vec2 uv)` helper + wrapper **[design]**.
- Uniform arrays are reported once by `get_shader_uniform_list()`; prefer separate
  `uniform vec4 u_<field>` uniforms for easy `set_shader_parameter` calls (15 fields).
- Shader compile errors are printed under `--headless` when the shader is loaded **[verified]** →
  cheap CI check.
- Shader docs: [CanvasItem shaders](https://docs.godotengine.org/en/4.8/tutorials/shaders/shader_reference/canvas_item_shader.html),
  [Screen-reading shaders](https://docs.godotengine.org/en/4.8/tutorials/shaders/screen-reading_shaders.html).

## GDExtension (godot-rust)

- godot-rust (`godot` crate) 0.5.6 supports Godot 4.8 via `api-4-7`; 0.5.5 breaks on 4.8
  (null `GDScriptTextDocument::foldingRange` method binds) —
  [gdext v0.5.6](https://github.com/godot-rust/gdext/releases/tag/v0.5.6),
  [godot-rapier-physics#671](https://github.com/appsinacup/godot-rapier-physics/pull/671).
- A cdylib with `#[derive(GodotClass)]` + `#[gdextension] unsafe impl ExtensionLibrary` built,
  loaded and executed on 4.8 here **[verified]**; `PackedByteArray` arguments/returns work.
- A fresh project needs `.godot/extension_list.cfg` (created by `godot --headless --import`)
  before `--script` runs can see the extension class **[verified]**.

## Performance / architecture guidance

- Keep numeric simulation + pixel painting in Rust (GDExtension), not GDScript. GDScript is fine
  for orchestration, input, UI, uniform updates. No C# (no dotnet on this machine).
- 60 Hz simulation in `_physics_process(delta)` in GDScript, calling `WaterCore.tick(delta)`;
  rendering updates in `_process` (or after tick) — matches Bevy's FixedUpdate/Update split.
- Texture updates: `Image.create_from_data(w, h, false, Image.FORMAT_RGBA8, bytes)` once +
  `ImageTexture.update(image)` per tick (cheap for 480×270); or `ImageTexture.create_from_image`.
  Use `Image.FORMAT_RGBA8` for data textures and `Image.FORMAT_RGBA8` + `source_color` sampling
  for the sRGB scene texture (`ImageTexture` stores sRGB as-is; shader hint decodes).
- CPU canvas pattern (fish/critters) maps to one `TextureRect`/`Sprite2D` with a 480×270
  `ImageTexture` updated per tick; particles: pool of `Sprite2D`s or a single `_draw()`.
- Testing: custom `SceneTree` script runners under `tests/` (like `~/Projects/godot game/tests`)
  or GUT/gdUnit4; headless Godot tests + `cargo test` for the Rust core.

## Pitfalls checklist

1. `source_color` on colour textures only (HDR 2D requirement).
2. Do not use `--headless` to verify rendering; it only validates scripts/shaders.
3. Linear-space PNGs from captures (convert before comparing).
4. `TAU`/`PI` const collisions; no `precision` statements.
5. Fresh-checkout GDExtension needs `--import` (or committed `.godot/extension_list.cfg`).
6. Texture repeat/filter hints: `filter_nearest, repeat_disable` on every data sampler.
7. Alpha blending changes under linear HDR — check overlays (world FX, night tint).
8. Don't rely on root-viewport size for capture or shader math — pass 480×270 via uniforms
   (Bevy shader already uses `u.ambient_and_grid.zw` as view size).
