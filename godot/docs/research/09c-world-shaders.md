# 09c — Smooth-terrain world shaders: WESL/WGSL → Godot 4.8 GDShader

Status: **done**. The 13 `src/smooth_terrain/shaders/*.wesl` overlays (2968 source lines) are
translated by `godot/tools/wesl_to_gdshader.py` into 13 generated
`godot/shaders/world_*.gdshader` files. No generated file was edited by hand.

Verification (Godot 4.8-stable headless):

```bash
python3 godot/tools/wesl_to_gdshader.py --all --check --quiet     # exit 0, all 18 up to date
godot --headless --path godot --script tests/check_shaders.gd    # SHADER CHECK PASS: 18/18
```

* `--all --check` also proves the five earlier shaders (`water_pixel`, `sky_pass`,
  `world_shader`, `world_shadow_mask`, `night_tint`) are byte-identical — they were not
  regenerated with any difference.
* `tests/check_shaders.gd` now holds the expected uniform interfaces of all 18 shaders
  (names, order, types), including the two uniform arrays
  (`u_rock_ramp`: `TYPE_PACKED_VECTOR4_ARRAY`, `wake_trail_points`: `TYPE_PACKED_VECTOR4_ARRAY`).
* A clean `/tmp` copy (`shaders/*.gdshader` + `tests/check_shaders.gd` + minimal
  `project.godot`) prints `SHADER CHECK PASS: 18/18`, exit 0. Breaking one generated shader
  in that copy makes the runner print `SHADER ERROR` + `SHADER CHECK FAILED: 1/18` and exit 1.
* No `SHADER ERROR` lines. The only translator warnings are two benign WESL-style
  `vec3 += scalar` compound assignments in `hash21` (sprite_reflection, sprite_shadow); Godot
  4.8 accepts vector+scalar arithmetic, so they compile unchanged.

Uniform-map doc for the original five: `02b-shader-port-notes.md`.

## Files

| key (`--shader`) | source `src/smooth_terrain/shaders/` | output `godot/shaders/` | src lines | gen lines | uniforms (vec4 / arrays / extra-buffer vec4 / textures) | world_position |
|---|---|---|---|---|---|---|
| `atmosphere` | `atmosphere.wesl` | `world_atmosphere.gdshader` | 173 | 194 | 8 / 0 / 0 / 1 | yes |
| `cloud_shadow` | `cloud_shadow.wesl` | `world_cloud_shadow.gdshader` | 82 | 92 | 2 / 0 / 0 / 1 | yes |
| `foliage_sway` | `foliage_sway.wesl` | `world_foliage_sway.gdshader` | 477 | 489 | 13 / 1 (rocks) / 0 / 3 | yes |
| `player_occlusion` | `player_occlusion.wesl` | `world_player_occlusion.gdshader` | 60 | 81 | 3 / 0 / 0 / 1 | yes + COLOR input |
| `shadow_composite` | `shadow_composite.wesl` | `world_shadow_composite.gdshader` | 133 | 151 | 4 / 0 / 0 / 2 | yes |
| `sprite_reflection` | `sprite_reflection.wesl` | `world_sprite_reflection.gdshader` | 129 | 152 | 4 / 0 / 0 / 1 | yes |
| `sprite_shadow` | `sprite_shadow.wesl` | `world_sprite_shadow.gdshader` | 242 | 271 | 7 / 0 / 0 / 1 | yes |
| `terrain_relief_mask` | `terrain_relief_mask.wesl` | `world_terrain_relief_mask.gdshader` | 73 | 91 | 3 / 0 / 0 / 1 | no |
| `terrain_relief` | `terrain_relief.wesl` | `world_terrain_relief.gdshader` | 150 | 161 | 5 / 0 / 0 / 2 | no |
| `weather_flash` | `weather_flash.wesl` | `world_weather_flash.gdshader` | 23 | 34 | 1 / 0 / 0 / 0 | no |
| `weather_ground` | `weather_ground.wesl` | `world_weather_ground.gdshader` | 211 | 229 | 4 / 0 / 0 / 0 | yes |
| `weather_overlay` | `weather_overlay.wesl` | `world_weather_overlay.gdshader` | 418 | 398 | 9 / 0 / 0 / 0 | yes |
| `world_water` | `world_water.wesl` | `world_water.gdshader` | 797 | 848 | 14 / 1 (wake) + 1 / 6 | no |

`world_water` is the one file that does not gain a `world_` prefix because its source already
has it; it lives beside the fixed-scene `water_pixel.gdshader` (which it does not replace).

Regenerating:

```bash
python3 godot/tools/wesl_to_gdshader.py --shader atmosphere     # one shader by key
python3 godot/tools/wesl_to_gdshader.py --shader world_water
python3 godot/tools/wesl_to_gdshader.py --all                   # all 18
python3 godot/tools/wesl_to_gdshader.py --all --check --quiet   # CI idempotence check
```

## Translator extensions made for these 13 shaders

All are in `godot/tools/wesl_to_gdshader.py`; none changes the output of the original five.

1. **`VertexOutput.world_position`** → global `varying vec4 v_world_position;` plus a
   `vertex()` function emitted only for shaders that reference it:

   ```glsl
   void vertex() {
       v_world_position = vec4((MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy * vec2(1.0, -1.0), 0.0, 1.0);
   }
   ```

   Bevy's `mesh2d::VertexOutput.world_position` is a `vec4` world position in px with **Y up**;
   Godot canvas space is **Y down**. Flipping Y makes the shaders' existing
   `vec2(in.world_position.x, -in.world_position.y)` equal Godot canvas world px (Y down).
   `MODEL_MATRIX * vec4(VERTEX, 0, 1)` is the node's canvas/world transform: place the quad /
   sprite node at its **Bevy world position with Y negated** (a full-view overlay at the
   camera top-left in world px; a prop quad at its Bevy quad transform with the same
   scale). Then the varying is the exact Bevy `world_position`. If instead the node is in a
   screen-fixed `CanvasLayer` at (0,0), `v_world_position = (screen_x, -screen_y)` — fine for
   the screen-space parts, but world-anchored patterns (Bayer dither, weather cells, occlusion)
   stay screen-locked. Only `.x/.y/.xy` are read by these shaders.
2. **`sprite_fn::sample_final_color(in.uv, in.instance_index)`** (only `player_occlusion`) →
   the fragment's incoming `COLOR`. The tokenizer/parser now accepts path-qualified calls
   (`mod::fn`). The entry helper gets an extra parameter
   `vec4 render_pixel(vec2 uv_in, vec4 in_color)` and the wrapper becomes
   `COLOR = render_pixel(UV, COLOR);`. Per Godot's canvas_item docs, `COLOR` at fragment entry
   is the vertex modulate × `texture(TEXTURE, UV)` of the node. The Bevy `instance_index`
   (sprite tint / UV transform / alpha cutoff live per instance in Bevy) has no Godot
   equivalent; one material/quad is one draw, so tint = node `modulate`/`self_modulate` and
   UV transforms = the node's texture/region/flip settings. The shader itself still does
   `if (color.a <= 0.0) discard;`, mirroring the alpha cut. **This shader must therefore be
   put on a node that has its own texture (Sprite2D / TextureRect), not a bare ColorRect**, or
   the sampled sprite colour will be missing.
3. **Multiple uniform buffers + uniform arrays.** All buffers of the material are flattened:
   primary `u` → `u_<field>` (as before); additional `var<uniform> <buffer>: <Struct>` →
   `<buffer>_<field>`. `world_water` therefore has `wake_trail_points` (a `uniform vec4
   wake_trail_points[14]`) and `weather_params` (`uniform vec4 weather_params`).
   `foliage_sway` has `uniform vec4 u_rock_ramp[8]`. In Godot
   `get_shader_uniform_list()` reports these as `TYPE_PACKED_VECTOR4_ARRAY` (38); set them
   from GDScript with `PackedVector4Array([Vector4(...), ...])`. Arrays get no uniform
   initializer (GDShader does not support array initializers); `uniform_defaults` uses `None`
   for them.
4. **Unsigned literals keep their `u` suffix** (`3u`, `4u`, `1u`) — needed in `world_water`
   (`min(uint(...), 3u)` etc. otherwise fails as float/int assignment).
5. **Vector comparisons** (`vecN < vecN` etc.) emit `lessThan` / `lessThanEqual` /
   `greaterThan` / `greaterThanEqual` / `equal` / `notEqual`, because Godot rejects
   `vec2 < vec2` operators. Used with `all(...)` in `world_water`'s glint test. Scalar
   comparisons are unchanged.
6. **`render_mode`** in `SHADERS[...]` now mirrors the Bevy material's blend state (see the
   blend table below); unknown modes are avoided; every shader still gets `unshaded`.
7. **Defaults** come from the Rust `Default` impl or the material constructor (noted per
   shader). Arrays have no initializer. Existing shaders keep their defaults and output
   byte-for-byte.

No manual patch was applied to any generated shader. `--all --check` stays idempotent.

## Shared conventions

* **Shader type / lighting:** all `shader_type canvas_item;` + `unshaded` (plus a blend mode
  where the Bevy material had one). Colours are linear, like the Bevy sources; `srgb()` /
  `srgb_rgb()` helpers convert sRGB palette constants in-shader. Keep the root 2D viewport in
  **HDR 2D** (`rendering/viewport/hdr_2d=true`, already in `project.godot`) so `source_color`
  decodes sRGB textures and >1.0 emissive cores (foliage glowcaps/fire, atmosphere additive
  cores) bloom. If the root is LDR, colours clamp and `source_color` is a no-op in the LDR
  path — same caveat as `02b`.
* **Sampler hints.** `source_color` only for textures whose bytes are sRGB-encoded art
  (`sprite_tex`, `scene_tex`, the cloud atlas if it were used). Data textures
  (`occlusion_tex`, `rock_data_tex`, `world_tex`, `shadow_mask_tex`, `relief_mask_tex`,
  `meta_tex`, `sim_tex`, `flow_tex`, the 512x288 cloud-shadow map) are **not** `source_color`.
  Target textures rendered by our own Godot shaders (`sky_tex`, `cloud_tex` reflection) are
  also **not** `source_color` because our canvas shaders write linear colour into the target
  (see risks). No `*_mipmap` filter hint is used, so sampler mipmapping is off / level 0,
  matching WGSL `textureSampleLevel(..., 0.0)` → Godot `texture()`.
* **UV 0..1.** `UV` is the node's 0..1 texture UV (`ColorRect`/`TextureRect`/`Sprite2D`).
  Full-view overlay quads must cover the view 1:1; the shaders snap pixel centers with
  `floor(uv * view_size)` / `floor(world_position)`.
* **Textures read with `textureLoad(tex, ivec, 0)`** → `texelFetch` (no filtering; data).
  **`textureSampleLevel(tex, sampler, uv, 0.0)`** → `texture()` (sampler hints control
  filtering/clamping). All shaders use nearest data textures and explicit pixel snapping.
* **`discard` is used** in terrain_relief, terrain_relief_mask (no), foliage_sway,
  player_occlusion, sprite_reflection, sprite_shadow, atmosphere. Godot compiles `discard`
  inside the helper function.
* **Render / pass z-order and blend mode are baked into the shader file** in Godot
  (unlike Bevy where the material's `specialize` chose them). Do not reuse a
  `blend_mul`/`blend_premul_alpha` shader as a plain alpha-blended material.

### Blend modes (Bevy material → generated Godot `render_mode`)

| shader | Bevy material blend | generated `render_mode` | notes |
|---|---|---|---|
| world_atmosphere | Shade: alpha blend; Add: One/One, alpha REPLACE | `unshaded` (blend_mix) | pass 0 returns (straight colour, total_a); pass 1 returns (add, 1.0). Under `blend_mix`, alpha 1.0 makes pass 1 exactly additive (`dst*(1-1)+add`), so both passes work with one shader/material type. Set `u_mood_and_pass.w = 0` / `1` on two materials. |
| world_cloud_shadow | Multiply (Dst, Zero) | `unshaded, blend_mul` | Godot `blend_mul` = `DST_COLOR, ZERO` RGB, alpha preserved. |
| world_foliage_sway | alpha blend | `unshaded` | straight alpha (col, base.a*tint.a); material is per prop. |
| world_player_occlusion | alpha blend | `unshaded` | straight alpha from node texture × tint; discards. |
| world_shadow_composite | Multiply (Dst, Zero) | `unshaded, blend_mul` | returns (linear multiply tint, 1.0). |
| world_sprite_reflection | alpha blend | `unshaded` | straight alpha (col, dist_fade), rendered to reflection target. |
| world_sprite_shadow | **Max** (One/One, Max) | `unshaded, blend_add` | Godot canvas_item has **no Max blend**; `blend_add` into an Rgba8 target is the closest emulation (see risks). Output is a mask (R cast, G contact), not a final colour. |
| world_terrain_relief_mask | Opaque | `unshaded, blend_disabled` | returns (cov, cov, 0, 1) into the Rgba8 relief-mask target. |
| world_terrain_relief | alpha blend | `unshaded` | straight alpha (premul/total_a, total_a). |
| world_weather_flash | Multiply (Dst, Zero) | `unshaded, blend_mul` | returns (factor, 1.0). |
| world_weather_ground | Premultiplied (One, OneMinusSrcAlpha) | `unshaded, blend_premul_alpha` | shader returns (premul, alpha); Godot premul blend matches. |
| world_weather_overlay | Premultiplied (One, OneMinusSrcAlpha) | `unshaded, blend_premul_alpha` | same. |
| world_water | alpha blend | `unshaded` | straight alpha (`col, world_alpha`). |

All 13 shaders are **viewport/pixel-art overlays**: `display/window/stretch` scale is expected
to be integer-snapped to the 480x270 virtual view as in the fixed-scene port, and the
`view_*` uniforms must match the actual drawing target size.

### `world_position` placement (what the varying means)

Bevy overlays are unit quads transformed to the camera and scaled to the view/cover size;
Bevy world coords are px with **Y up**; a fragment's screen-down Y is `-world_position.y`.
The translated `vertex()` converts Godot canvas px (Y down) to Bevy-style world px (Y up).

* **World-anchored full-view overlays** (atmosphere, cloud_shadow, shadow_composite,
  weather_ground, weather_overlay): put the ColorRect/quad in world canvas space (a child of
  the world/camera-following layer) with top-left at the camera's world top-left in **Godot
  canvas px** and size = view size (480x270). Then `v_world_position` matches Bevy's world px
  at every camera scroll, and the Bayer/weather cells stay locked to the ground. The
  view-local quantities (atmosphere light positions, shadow `relief_rect`, uv) still use
  view px, as in Bevy.
* **Sprite overlays** (foliage_sway, sprite_reflection, sprite_shadow, player_occlusion): the
  node's canvas transform must reproduce the Bevy sprite quad: canvas position =
  `(bevy_x, -bevy_y)` of the quad center, scale = quad size / texture size (+ Sprite2D
  `centered` default fits a centered Bevy quad). UV must span 0..1 across the quad
  (`ColorRect`/`TextureRect`/`Sprite2D` default). `foliage_sway` and `sprite_reflection`
  then recover `world_base` from `in.world_position` with `u.size_info` (sprite width/height
  and padded quad width/height).
* **Screen-fixed full-view overlays** (terrain_relief_mask, terrain_relief, world_water) do
  not use `world_position`; terrain_relief uses `u_params.zw` (view origin) for world-locked
  dither; world_water uses `u_world_origin.xy`.

## Per-shader uniform maps

Every entry below is the exact `ShaderMaterial.set_shader_parameter(name, value)` name.
Uniform declaration order = Rust struct field order. All `u_*` are `Vector4` unless marked
`PackedVector4Array`; texture uniforms are `Texture2D`.

### `world_atmosphere.gdshader` — `AtmosphereUniforms` (`shader_fx.rs:403`)

Blend: `unshaded` (blend_mix). Two materials share the shader: **pass 0**
(`u_mood_and_pass.w = 0`) is the optional screen shade/vignette (returns straight colour +
alpha; discards when nothing to draw), **pass 1** (`w = 1`) is additive local lights + HDR
emissive cores. Both materials have `cloud_shadow_tex`; the full-view quads are placed at the
camera (see above) and lights are passed in **view-local px** (`px = floor(uv*view)+0.5`), while
`world_position` only anchors the Bayer dither grid.

Defaults = derived `Default` (all zero = everything off/invisible).

| uniform | default | components |
|---|---|---|
| `u_time_and_screen` | (0,0,0,0) | elapsed_secs, view_w, view_h, vis_w/cover_w |
| `u_light_dir` | (0,0,0,0) | light_x, light_y, light_z, light_strength |
| `u_cloud_params` | (0,0,0,0) | cloud_wind_x, cloud_wind_y, cloud_coverage, cloud_mode (0 off / 1 subtle / 2 soft; only `.w > 0.5` gates the god-ray cloud occlusion) |
| `u_mood_and_pass` | (0,0,0,0) | day_factor, twilight_factor, night_factor, **pass_id** (0 shade / 1 additive) |
| `u_fx_flags` | (0,0,0,0) | god_rays_on, point_lights_on, grade_on, vis_h/cover_h |
| `u_bonfire` | (0,0,0,0) | fire_a_x (view px), fire_a_y (view px), fire strength/pulse, bloom_boost |
| `u_lights_a` | (0,0,0,0) | glowcap_a_x, glowcap_a_y, glowcap_b_x, glowcap_b_y (view px) |
| `u_lights_b` | (0,0,0,0) | fire_b_x, fire_b_y, fire strength, unused (view px) |

| sampler | binding | Bevy format / sampler | hint | expected |
|---|---|---|---|---|
| `cloud_shadow_tex` | 1 | Rgba8Unorm data, nearest, clamp | `filter_nearest, repeat_disable` | 512x288 cloud-shadow map from terrain sky pass (R = coverage). Sampled only when god rays are on and `cloud_params.w > 0.5`; a 1x1 black dummy works when clouds are off. |

### `world_cloud_shadow.gdshader` — `CloudShadowUniforms` (`shader_fx.rs:348`)

Multiply overlay above all world sprites, below night tint/atmosphere; full-view quad spans
the cloud map's cover rect (UV 0..1 across it). `world_position` anchors the Bayer dither.

Defaults = derived `Default` (all zero; `params.x < 0.5` returns white = no-op).

| uniform | default | components |
|---|---|---|
| `u_params` | (0,0,0,0) | cloud_mode (0 off / 1 subtle / 2 soft — shader only checks `< 0.5`), peak_opacity (0.20/0.34), overall_opacity (1.0), storm 0..1 |
| `u_view_info` | (0,0,0,0) | cloud-map target_w, target_h, unused, unused (only `.xy` read) |

| sampler | binding | format / sampler | hint | expected |
|---|---|---|---|---|
| `cloud_shadow_tex` | 1 | Rgba8Unorm data, nearest, clamp | `filter_nearest, repeat_disable` | 512x288 (R = coverage); snapped pixel-center lookups using `u_view_info.xy`. |

### `world_foliage_sway.gdshader` — `FoliageUniforms` (`shader_fx.rs:131`)

Per-prop sprite material (alpha blend). Entry is a padded quad:
`size_info` gives sprite_w/h and quad_w/h in px; UV 0..1 maps across the padded quad; the
shader remaps to sprite UV (bottom-anchored), may `discard` (ground rows, front-crown cut,
alpha < 0.05, terrain occlusion), samples `sprite_tex` via `texture()`, does rock shading/rim/
point light/emissive, and returns straight alpha `(col, base.a * tint.a)`. Colours >1 are
intentional HDR emissive (needs HDR 2D + bloom to read as glow).
`world_position` is required (wind field + occlusion depth test). No `in.color` read; `tint`
uniform carries tinting.

Defaults = derived `Default` (all zero). `u_rock_ramp` is a `PackedVector4Array` of 8
swatches; all other vectors zero. Typical live values come from `shader_fx.rs` sync
(`speed`, `light_dir`, etc.); GDScript must populate the same fields.

| uniform | default | components |
|---|---|---|
| `u_time_and_wind` | (0,0,0,0) | elapsed_secs, wind_strength, wind_gust, sway_mode (0 off / 1 pixel / 2 smooth) |
| `u_sway_params` | (0,0,0,0) | sway_amp_px, sway_freq, phase_seed, kind (0 rigid / 1 tree / 2 bush / 3 crystal / 4 fire) |
| `u_size_info` | (0,0,0,0) | sprite_w_px, sprite_h_px, quad_w_px, quad_h_px |
| `u_player_push` | (0,0,0,0) | player_rel_x_px, player_rel_y_px, push_radius_px, push_strength |
| `u_light_dir` | (0,0,0,0) | light_x, light_y, light_z, light_strength |
| `u_fx_flags` | (0,0,0,0) | rim_enabled, emissive_boost, night_factor, unused |
| `u_tint` | (0,0,0,0) | r, g, b, alpha (live = (1,1,1,1)) |
| `u_point_light` | (0,0,0,0) | light_dx_px, light_dy_px (from sprite bottom-center), radius_px, intensity |
| `u_point_color` | (0,0,0,0) | r, g, b, unused |
| `u_occlusion_view` | (0,0,0,0) | view_origin_x, view_origin_y, view_w, view_h of the terrain elevation view (screen px, top-left, Y down) |
| `u_occlusion_params` | (0,0,0,0) | base_world_y (or 0 if unused), depth_bias_px, occluder_enabled 0/1, base_ground_z |
| `u_layer_info` | (0,0,0,0) | layer (0 normal/back, 1 front crown), split_row_px, wave_phase, ground_rows |
| `u_rock_ramp` | `vec4[8]` array (no initializer) | 8 linear-RGB stone-ramp swatches, darkest→lightest; `.rgb` used (`.a` unused) |
| `u_rock_info` | (0,0,0,0) | ramp_len (0 → analytic rock fallback), 0, 0, 0 |

| sampler | binding | format / sampler | hint | expected |
|---|---|---|---|---|
| `sprite_tex` | 1 | Rgba8UnormSrgb sprite art, nearest (Bevy `ImagePlugin::default_nearest`), clamp | `source_color, filter_nearest, repeat_disable` | prop sprite, sprite_w × sprite_h |
| `occlusion_tex` | 3 | Rgba8Unorm data (R = elevation px, 0..255), nearest, clamp | `filter_nearest, repeat_disable` | relief elevation view (see size table) |
| `rock_data_tex` | 5 | Rgba8Unorm data (RG normal xy, B ridge/cavity bias, A tone code), nearest, clamp | `filter_nearest, repeat_disable` | same dimensions as the sprite (1×1 dummy with A=0 for non-rocks) |

### `world_player_occlusion.gdshader` — `PlayerOcclusionUniforms` (`occlusion.rs:44`)

Applies to the explorer's body / submerged silhouette / contact-shadow sprites (Bevy
`SpriteMaterial` extension). **Special entry mapping:** the source's
`sprite_fn::sample_final_color(in.uv, in.instance_index)` becomes the fragment's incoming
`COLOR` (node's own texture sampled at UV × modulate) via the generated
`render_pixel(UV, COLOR)` wrapper. Must be on a textured node (Sprite2D / TextureRect);
a bare ColorRect would give no sprite colour. The shader discards alpha ≤ 0 and, when
`u_anchor.z > 0.5`, discards fragments whose elevation is below the terrain elevation texel
at the fragment's screen pixel. `world_position` gives the sprite world px; elevation uses
Bevy Y-up (`anchor.x + world_position.y`) or the fixed `ground.x` in decal mode (`anchor.w > 0.5`).

Defaults: Rust struct `Default` is zero; `create_player_occlusion_mats` (occlusion.rs:117)
sets the body material `anchor = (0, TERRAIN_OCCLUSION_BIAS_PX=1, 0, 0)`. The contact-shadow
(decal) material sets `anchor = (ground_z, 1, 1, 1)`. Generated default follows the body
initialiser.

| uniform | default | components |
|---|---|---|
| `u_view_rect` | (0,0,0,0) | view_origin_x, view_origin_y, view_w, view_h in screen px (Y down), matching the relief view texture |
| `u_anchor` | (0,1,0,0) | anchor (billboard: world row of sprite base, game-world Y down; decal: fixed ground elevation), depth_bias_px (1.0), enabled 0/1, decal_mode 0/1 |
| `u_ground` | (0,0,0,0) | ground_z at the explorer's feet (0,0,0 unused) |

| sampler | binding | format / sampler | hint | expected |
|---|---|---|---|---|
| `occlusion_tex` | 21 | Rgba8Unorm data (R = elevation px, 0..255), nearest, clamp | `filter_nearest, repeat_disable` | relief elevation view (see size table) |

There is no `sprite_tex` uniform: the sprite texture comes through the node's `TEXTURE`
(see entry mapping). Set node `modulate`/`self_modulate` for tint; the Bevy alpha-cutoff/UV
transform is replaced by the node's own flip/region settings.

### `world_shadow_composite.gdshader` — `ShadowCompositeUniforms` (`shader_fx.rs:292`)

Single multiply pass above world sprites/below cloud shadow: unions sprite cast/contact
(`shadow_mask_tex` R/G) and cliff relief shadow (`relief_mask_tex` R) with one ordered-dither
quantiser, returns linear multiply colour `(mult, 1.0)`. `world_position` gives screen-space
px for the Bayer grid and the `relief_rect` sample rectangle. Full-view quad spanning the
shadow-mask cover rect; `uv` snaps to `u_view_info.xy` texels.

Defaults = derived `Default` (all zero; `shadow_params.x < 0.5` returns white = no-op).

| uniform | default | components |
|---|---|---|
| `u_shadow_params` | (0,0,0,0) | shadow_mode (0 off, 1 crisp pixel-locked, 2 dithered 5-tap penumbra), softness_px in mask texels, cast_alpha (0..0.85), cliff_enabled 0/1 |
| `u_view_info` | (0,0,0,0) | mask_w, mask_h, light_strength (0..1, gates cast/cliff), unused |
| `u_shadow_tint` | (0,0,0,0) | shadow_tint_r, g, b (linear multiply colour), unused |
| `u_relief_rect` | (0,0,0,0) | relief_origin_x, relief_origin_y, relief_w, relief_h in screen px (Y down); `relief_w <= 0` skips cliff shadows |

| sampler | binding | format / sampler | hint | expected |
|---|---|---|---|---|
| `shadow_mask_tex` | 1 | Rgba8Unorm data (R = cast coverage, G = contact closeness), nearest, clamp | `filter_nearest, repeat_disable` | shadow-mask target, dims up to 1024 (see size table); 5-tap mode reads ±`round(softness)` mask texels |
| `relief_mask_tex` | 3 | Rgba8Unorm data (R = heightfield shadow coverage), nearest, clamp | `filter_nearest, repeat_disable` | relief-mask target, same dims as the relief view |

### `world_sprite_reflection.gdshader` — `SpriteReflectionUniforms` (`shader_fx.rs:252`)

Rendered into the planar reflection target (Bevy render layer 7, alpha blend, transparent
clear), one emitter per prop + the explorer; sampled by `world_water`'s `cloud_tex`. UV 0..1
over the mirrored quad; discards when `sway_meta.w < 0.5`, outside sprite UV, alpha < 0.85.
`world_position` recovers the sprite waterline anchor for the shared wind field. Returns
straight alpha `(col * undercut * (1+emissive*0.28), dist_fade)`.

Defaults = derived `Default` (all zero; disabled).

| uniform | default | components |
|---|---|---|
| `u_sway_info` | (0,0,0,0) | elapsed_secs, wind_strength, sway_amp_px, sway_phase (phase currently unused by body) |
| `u_sway_meta` | (0,0,0,0) | sway_freq, sway_kind (0 rigid / 1 tree / 2 bush), sway_mode, enabled 0/1 (below 0.5 discards) |
| `u_size_info` | (0,0,0,0) | sprite_w_px, sprite_h_px, quad_w_px, base_offset_y_px |
| `u_refl_params` | (0,0,0,0) | flip_x (<0 flips), fade_power, emissive_boost, unused |

| sampler | binding | format / sampler | hint | expected |
|---|---|---|---|---|
| `sprite_tex` | 1 | Rgba8UnormSrgb sprite art, nearest, clamp | `source_color, filter_nearest, repeat_disable` | prop/player sprite (sprite_w × sprite_h) |

### `world_sprite_shadow.gdshader` — `SpriteShadowUniforms` (`shader_fx.rs:187`)

Emits the offscreen shadow mask (Bevy `BlendOperation::Max`, Rgba8Unorm target, nearest).
Per-pixel sheared silhouette projection of the sprite's opaque art, plus analytic contact
ellipse; `discard`s when off or no coverage. Returns `(cast, contact, 0, 1)` — **not** a
screen colour; output must go into the R/G mask target. `world_position` recovers the sprite
ground anchor for the shared wind field. Blend caveat: generated with `blend_add` because
Godot canvas_item has no Max mode (see risks).

Defaults = derived `Default` (all zero; `shadow_params.x < 0.5` discards).

| uniform | default | components |
|---|---|---|
| `u_shadow_params` | (0,0,0,0) | shadow_mode, softness_px, opacity (0.40+0.10*day for props; 0.44 for player), perspective_y_scale (0.64) |
| `u_light_dir` | (0,0,0,0) | light_x, light_y, light_z, light_strength |
| `u_size_info` | (0,0,0,0) | sprite_w_px, sprite_h_px, quad_w_px, quad_h_px |
| `u_anchor_info` | (0,0,0,0) | base_offset_y_px, hover_height_px, scale_x_flip, shadow_mode (1 visible-sprite silhouette + contact; 2 rock cast mask + contact; 3 rock cast mask without central contact) |
| `u_sway_info` | (0,0,0,0) | elapsed_secs, wind_strength, sway_amp_px, sway_phase |
| `u_sway_meta` | (0,0,0,0) | sway_freq, sway_kind (0 rigid / 1 tree / 2 bush), contact_ao_strength, sway_mode |
| `u_shadow_color` | (0,0,0,0) | shadow_r, g, b (carried for material parity; the shader body uses only `.w`), foot_radius_px (contact ellipse radius = foot_radius * 0.72) |

| sampler | binding | format / sampler | hint | expected |
|---|---|---|---|---|
| `sprite_tex` | 1 | Rgba8UnormSrgb sprite art **or** rock cast mask (alpha = coverage), nearest, clamp | `source_color, filter_nearest, repeat_disable` | sprite_w × sprite_h; for rocks the baked rock-cast mask (Rgba8UnormSrgb, same dims) |

### `world_terrain_relief_mask.gdshader` — `ReliefMaskUniforms` (`relief.rs:272`)

Offscreen heightfield shadow mask pass (Bevy render layer 6, camera clear black, opaque,
1 texel = 1 world px, Rgba8Unorm, nearest). Runs a screen-px-bounded ray march (up to 384
steps) over `world_tex` R elevation; returns `(cov, cov, 0, 1)`. No `world_position` use:
UV 0..1 over the relief view, `dims` from `u_time_and_screen.yz`. Full-view quad at origin
with size = view.

Defaults = derived `Default` (all zero; light_strength < 0.02 returns empty mask).

| uniform | default | components |
|---|---|---|
| `u_time_and_screen` | (0,0,0,0) | elapsed_secs, view_w, view_h, y_scale (1.0) |
| `u_light_dir` | (0,0,0,0) | light_x, light_y, light_z, light_strength (sun day / moon night) |
| `u_params` | (0,0,0,0) | max_height_px, unused, unused, unused (**not read by the shader body**; kept for struct/binding parity) |

| sampler | binding | format / sampler | hint | expected |
|---|---|---|---|---|
| `world_tex` | 1 | Rgba8Unorm data (R = elevation px 0..255; G gloss, B kind, A elevated), nearest, clamp | `filter_nearest, repeat_disable` | relief elevation view (dims in `u_time_and_screen.yz`); texelFetch only |

Target: same dimensions as the relief view; R = shadow coverage (G = unused/B=0/A=1).

### `world_terrain_relief.gdshader` — `ReliefUniforms` (`relief.rs:233`)

Surface overlay pass under every sprite (Bevy material alpha blend; the "shadow pass" quad
is hidden in Bevy — cliff shadows go through `shadow_composite`). UV 0..1 over the relief
view; `discard`s when `params.x < 0.5` (inactive) or `params.y >= 0.5` (legacy shadow pass).
Adds cliff-base contact AO + rock/cliff form shading + sun/moon catch on elevated rock pixels
with a world-anchored Bayer dither keyed from `params.z/w` view origin. Returns straight alpha
`(premul/total_a, total_a)`. No `world_position` use.

Defaults = derived `Default` (all zero; inactive → discards).

| uniform | default | components |
|---|---|---|
| `u_time_and_screen` | (0,0,0,0) | elapsed_secs, view_w, view_h, y_scale (1.0) |
| `u_sun_dir` | (0,0,0,0) | light_x, light_y, light_z, light_strength |
| `u_mood` | (0,0,0,0) | day_factor, twilight_factor, night_factor, unused |
| `u_fx_strength` | (0,0,0,0) | shadow_strength (unused in surface body), ao_strength, form_strength, sun_catch_strength |
| `u_params` | (0,0,0,0) | active 0/1, pass_id (0 surface / 1 legacy hidden), view_origin_x, view_origin_y |

| sampler | binding | format / sampler | hint | expected |
|---|---|---|---|---|
| `world_tex` | 1 | Rgba8Unorm data (R = height px, G gloss, B kind code 0 ground / 2 rock, A elevated 0/1), nearest, clamp | `filter_nearest, repeat_disable` | relief elevation view (dims in `u_time_and_screen.yz`); texelFetch only |
| `shadow_mask_tex` | 3 | Rgba8Unorm data, nearest, clamp | `filter_nearest, repeat_disable` | **unused by the shader body**; kept so binding slots match `ReliefMaterial` (any placeholder texture is fine) |

### `world_weather_flash.gdshader` — `WeatherFlashUniforms` (`weather.rs:369`)

Multiply exposure-lift pass (Bevy top weather layer). No textures; full-view quad. Returns
`(vec3(1.0) + vec3(0.294, 0.412, 0.706) * flash, 1.0)`; with `blend_mul` the frame is
multiplied by the factor (peak flash 0.34 ≈ 1.10/1.14/1.24).

Defaults = derived `Default` (all zero → factor 1.0 = no-op).

| uniform | default | components |
|---|---|---|
| `u_flash` | (0,0,0,0) | flash envelope 0..0.34, unused, unused, unused |

### `world_weather_ground.gdshader` — `WeatherGroundUniforms` (`weather.rs:313`)

Premultiplied-alpha ground weather overlay (z 0.08: above terrain, below water overlay 0.15
and sprites). Wet ground tint in 5 Bayer steps + puddles/glints/ripples, blowing dust, 5-step
snow cover, rain splash ticks/rings. World-anchored via `world_position` (never view-locked);
full-view quad at camera/world top-left. Returns `(premul, total_a)`; early-returns
`vec4(0.0)` when no weather; discards nothing.

Defaults = derived `Default` (all zero → weather sum < 0.015 → transparent).

| uniform | default | components |
|---|---|---|
| `u_time_view` | (0,0,0,0) | elapsed_secs, view_w_world_px, view_h_world_px, zoom |
| `u_weather` | (0,0,0,0) | wetness, snow_cover, dust, rain (each 0..1) |
| `u_mood` | (0,0,0,0) | day_factor, twilight_factor (shader reads `.y`), night_factor, unused |
| `u_wind` | (0,0,0,0) | wind_x, wind_y, storm, unused (**not read by body**; kept for material parity) |

No textures.

### `world_weather_overlay.gdshader` — `WeatherOverlayUniforms` (`weather.rs:230`)

Two premultiplied-alpha quads share the shader (both `blend_premul_alpha`):
**pass 0** (`mood_pass.w = 0`, Bevy z 4.9, below night tint) = world-anchored Bayer-dithered
mist banks; **pass 1** (`w = 1`, z 5.2, above night tint) = engraved rain, drifting snow,
dust veil, sand streaks, wind-blown leaves/petals and the storm lightning flash/bolt.
Patterns use `world_position` (world px) with `zoom` for precipitation lanes; `uv` is passed
to the fog layering. Premultiplied output `(premul + add, alpha)` (bolt core can exceed 1.0
for bloom).

Defaults = custom `impl Default for WeatherOverlayUniforms` (weather.rs:250).

| uniform | default | components |
|---|---|---|
| `u_time_view` | (0, 480, 270, 1) | elapsed_secs, view_w_world_px, view_h_world_px, zoom |
| `u_precip` | (0,0,0,0) | rain, snow, storm, fog |
| `u_air` | (0,0,7,2.5) | dust, leaves, wind_x_world_px_s, wind_y_world_px_s |
| `u_surface` | (0,0,0,0) | gust 0..1, wetness, snow_cover, lightning_flash 0..max (only `.x` = gust is read by the body; the rest is carried for material parity — the bolt is driven by `u_lightning`) |
| `u_lightning` | (0,0,0,0) | bolt_x 0..1, bolt_seed 0..1, bolt 0..1, unused |
| `u_mood_pass` | (1,0,0,1) | day_factor, twilight_factor, night_factor, **pass_id** (0 fog / 1 precip) |
| `u_fog_tint` | (199,213,212,0) | sRGB 0..255 fog colour rgb, unused (the source computes fog colours from constants; these feed material parity) |
| `u_leaf_a` | (250,246,232,0) | sRGB 0..255 primary leaf/petal colour |
| `u_leaf_b` | (244,196,208,0) | sRGB 0..255 secondary leaf/petal colour |

No textures.

### `world_water.gdshader` — `WaterUniforms` (`water.rs:2426`) + `WakeTrailUniforms` (`water_world.rs:118`) + `WaterWeatherUniforms` (`water_world.rs:134`)

Dedicated open-world water overlay (extracted from `water_pixel.wesl`; uses `scene/meta/sim/
flow/sky/cloud` like it, but only the open-world style path). Straight alpha
(`col, world_alpha`), full-view quad, UV 0..1, `textureLoad`/`texelFetch` on view-sized data
textures and `texture()` for sim/scene/sky/cloud; no `world_position` (world-anchored
patterns use `u_world_origin.xy`, view top-left world px). **Uniform naming:** extra buffers
are `wake_trail_points` (`PackedVector4Array`, 14) and `weather_params` (`Vector4`).
Defaults = initial `WorldWaterMaterial` in `WorldWater::new()` (water_world.rs:501), i.e.
`WaterConfig::default()` + world overrides. `flow_params.w` is `world.seed & 0x3FF`; the
generated default uses 0.0 as a placeholder — set it from the world seed.
**Body usage:** the shader body reads `u_time_and_params.x/y/w`, `u_ambient_and_grid.zw`,
`u_sky_mood.z`, `u_world_origin.xy`, `u_char_info.x/y/z`, `u_char_anim.z/w`,
`wake_trail_points` and `weather_params.x`, plus the six textures. The remaining fields
(`visual_params`, `cenote_bounds`, `waterfall`, `sun_info`, `flow_params`, `sky_params`,
`sky_rot`, `sky_wind`, `sky_mood.xyw`, `time_and_params.z`, `ambient_and_grid.xy`,
`weather_params.yzw`) are kept in the uniform interface for binding parity with Bevy;
Godot's compiler folds the unused ones. Setting them as Bevy does is harmless.

| uniform | default | components |
|---|---|---|
| `u_time_and_params` | (0, 0.64, 1.95, 1) | elapsed_secs, perspective_y_scale, wave_slope_light_strength, caustics_strength |
| `u_visual_params` | (0.042, 0.44, 0.36, 1) | shore_foam_depth, crest_foam_threshold, sparkle_threshold, bayer_dither_enabled |
| `u_ambient_and_grid` | (0.085, 1, 480, 270) | ambient_swell_amp, ambient_enabled, **view_width, view_height** (used for the pixel grid and UV snapping) |
| `u_cenote_bounds` | (240, 135, 240, 135) | cx, cy, rx, ry (**unused in the world-6 branch**; kept for parity) |
| `u_waterfall` | (0,0,0,0) | waterfall box (**unused in the world branch**) |
| `u_char_info` | (0,0,0,0) | char_x, char_y (view px), char_in_water 0/1, facing Dir8 0..7 |
| `u_char_anim` | (0,0,0,0) | moving 0/1, locomotion_phase (radians), lift (px), water_depth |
| `u_sun_info` | (0, 1, 0, 1) | sun_dir xyz, sun_visibility |
| `u_flow_params` | (6, 32, 0.85, 0) | scene_mode (6 = open world), flow_uv_speed, flow_phase_freq, flora_seed (world.seed & 0x3FF) |
| `u_sky_params` | (1, 0.62, 0.55, 1) | sky_reflection_enabled, reflection_strength, wave_normal_tilt, perspective_strength |
| `u_sky_rot` | (1, 0, 1, 0) | cos_sky_yaw, sin_sky_yaw, world_fx_active (z=1 disables the baked shadow flag so meta.a carries the shoreline fade), unused |
| `u_sky_mood` | (1, 0, 0, 0.53) | day_factor, twilight_factor, night_factor, cloud_coverage |
| `u_sky_wind` | (7, 2.5, 0, 0) | wind_x, wind_y, cloud_time_secs, moon_visibility |
| `u_world_origin` | (0,0,0,0) | view top-left world x, y (world screen px), unused, unused |
| `wake_trail_points` | `vec4[14]` array (no initializer; all zero) | 14 slots of (world_screen_x, world_screen_y, age 0..1, strength; strength 0 = empty). Set with `PackedVector4Array` |
| `weather_params` | (0, 0, 7, 2.5) | rain 0..1, snow 0..1, wind_x, wind_y (rain rings on the water; wind currently unused by this shader) |

| sampler | binding | Bevy format / sampler | hint | expected |
|---|---|---|---|---|
| `scene_tex` | 1 | Rgba8UnormSrgb, nearest, clamp | `source_color, filter_nearest, repeat_disable` | view_w × view_h (480x270 default) terrain bed/land colours; sRGB bytes decoded to linear (`source_color` applies to both `texture()` and `texelFetch`, mirroring Bevy's Rgba8UnormSrgb) |
| `meta_tex` | 3 | Rgba8Unorm data, nearest, clamp | `filter_nearest, repeat_disable` | view_w × view_h: R solid (>0.5), G depth_raw 0..1, B estuary ×230 (lily code range 0.93..0.97 is tested too), A world_alpha/shoreline fade |
| `sim_tex` | 5 | Rgba8Unorm data, nearest, clamp | `filter_nearest, repeat_disable` | **half view** (view_w/2 × view_h/2 = 240x135 default): R wave height (centered 0.5, *3), G dh/dx (centered 0.5, /0.45), B dh/dy, A foam 0..1; sampled at `pos / view_size` (normalized) |
| `flow_tex` | 7 | Rgba8Unorm data, nearest, clamp | `filter_nearest, repeat_disable` | view_w × view_h: R/G flow dir encoded 0.5+0.5*d (used as r*2-1), B flow speed / beach exposure, A style code (`round(a*5)`: 0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp) or wetness on beach sand pixels |
| `sky_tex` | 9 | sky pass mode 0 target, Linear, Repeat U / Clamp V | `filter_linear, repeat_enable` | 512×256 equirect sky from `sky_pass.gdshader`; **no `source_color`** (linear values written by our shader), same as `water_pixel` |
| `cloud_tex` | 11 | planar reflection target (Rgba8UnormSrgb in Bevy, nearest, clamp); shader binding name reused | `filter_nearest, repeat_disable` | view_w × view_h reflection target rendered from `world_sprite_reflection.gdshader` (alpha = coverage); **no `source_color`** in the Godot linear pipeline (see risks) |

**Note on `scene_tex` and `texelFetch`:** WGSL `textureLoad(scene_tex, px, 0)` on an
`Rgba8UnormSrgb` texture converts sRGB→linear, exactly like Godot's `texelFetch` on a
`source_color` sampler uniform in the HDR 2D path (Godot applies the `source_color` decode).
The shader uses `texelFetch(scene_tex, ...)` in most places and `texture(scene_tex, ...)` for
the lily sample; both use the same hint.

## Texture sizes / coordinate conventions (smooth_terrain)

| texture | size | content / notes |
|---|---|---|
| relief elevation view (`world_tex`, `occlusion_tex`) | `relief_view_dims(cover_w, cover_h)` = ceil(cover_w) × ceil(cover_h), each clamped 16..2048; typically 480x270 at zoom 1 in a 16:9 window and grows with zoom-out | R = elevation px (0..255), G = gloss, B = kind (0 ground / 2 rock-cliff), A = elevated flag. 1 texel = 1 world px, top-left origin, Y down. Created as Rgba8Unorm with nearest sampler in `relief.rs:376`; rebuilt when the view/zoom changes. |
| relief mask (`relief_mask_tex` target, generated by `world_terrain_relief_mask`) | same dims as relief view | R = heightfield shadow coverage 0..1; G = copy of R; B = 0; A = 1. Rgba8Unorm target, nearest. |
| shadow mask (`shadow_mask_tex` target, generated by `world_sprite_shadow`) | `shadow_target_dims(cover_w, cover_h)`: 1 texel ≈ 1 world px, longest side capped at 1024; typically 480x270 at zoom 1 | R = Max-unioned cast silhouette coverage, G = soft contact coverage, B = 0, A = 1. Rgba8Unorm target, nearest, transparent clear. |
| cloud-shadow map (`cloud_shadow_tex` for atmosphere/cloud_shadow) | **512×288** (`sky.rs:49-50` CLOUD_TEX_W/H), Rgba8Unorm data, nearest, clamp | R = cloud-shadow coverage; rendered by `sky_pass.wesl` mode 1 with `SkyPassUniforms {time_and_mode=(t,1,512,288), map_params=(cover_w,cover_h,1.0,0), map_origin=(cam_x, cam_screen_y)}`. |
| sprite / rock data textures | sprite art: sprite_w × sprite_h (per prop); rock_data_tex: same dims | sprite art Rgba8UnormSrgb; rock data Rgba8Unorm (RG normal xy, B ridge/cavity bias, A tone code; 0 = not a rock). Player sprites likewise use their sheet frame. |
| `sky_tex` (world_water) | 512×256 | equirect sky, `sky_pass.gdshader` mode 0, linear values; `filter_linear, repeat_enable`, no `source_color` (same as 02b). |
| `cloud_tex` (world_water) | view_w × view_h (same as water view, e.g. 480x270) | reflection target rendered by `world_sprite_reflection` on a transparent clear (Bevy REFLECTION_LAYER 7); nearest sampling; alpha = sprite reflection coverage. |
| world water scene/meta/flow | view_w × view_h (`WorldWater::view_size`, typically 480x270; the shader gets the grid from `u_ambient_and_grid.zw`) | scene sRGB, others data; see channel table above. |
| world water sim | view_w/2 × view_h/2 (240×135 default) | PDE wave/foam data; sampled with normalized `pos / view_size`. |
| weather/atmosphere overlays | no textures | all procedural (world px from `world_position`), full-view quads. |

All 480x270-style textures use the same top-left-origin, row-major layout as the view
(no vertical flip), identical to the fixed-scene port.

## Wiring notes (what the Rust systems do, for the Godot side)

* **`world_atmosphere`** — two full-view quads at the camera (shade at z, add at z+0.5)
  using two `ShaderMaterial`s of the same shader: `u_mood_and_pass.w = 0` and `1`. Pass 0
  almost always discards (grade off by default); pass 1 needs `u_fx_flags.y = 1` (point
  lights) to draw pools/cores. Light coordinates (`u_bonfire.xy`, `u_lights_a`, `u_lights_b.xy`)
  are **view-local px** (`floor(uv*view)+0.5`), not world px; `world_position` only anchors
  the dither. `cloud_shadow_tex` is 512×288; set the two `vis/cover` ratios in
  `u_time_and_screen.w` / `u_fx_flags.w` when the window aspect differs from the cloud map's
  cover rect. Feed day/twilight/night, light dir/strength, cloud coverage/mode and
  `bloom_boost` from the Godot sky/weather state.
* **`world_cloud_shadow`** — one multiply quad spanning the cloud-map cover rect
  (`u_view_info.xy = 512,288`, UV snapped), above sprites, below night tint/atmosphere.
  `u_params = (cloud_mode, peak_opacity, overall_opacity, storm)`: `x=0` turns it off (returns
  white); colours are the shader's own cool #9EC2F0 / storm slate ramp.
* **`world_foliage_sway` / `world_sprite_reflection` / `world_sprite_shadow`** — one
  material (and texture/rock data) per prop; clone the ShaderMaterial per prop. Feed the
  same per-prop values the Bevy `PropFx` sync computes from `prop_look` (sprite/quad sizes,
  sway kind/amp/freq/phase, layer/crown split, rock ramp + rock len, tint, occlusion view /
  base_world_y / ground_z) and the shared time/sky/player/light values. `world_position`
  depends on the node transform (see above). Reflection emitters render into the reflection
  SubViewport that `world_water.cloud_tex` samples; shadow emitters render into the shadow
  mask target that `world_shadow_composite` samples. `world_sprite_shadow`'s `shadow_color`
  feeds the composite's `shadow_tint` via the Bevy sync (compute the per-prop colour in
  GDScript from light/day exactly as `shader_fx.rs` does).
* **`world_player_occlusion`** — body/submerged silhouette/contact-shadow sprites: nodes must
  carry the sprite texture (incoming `COLOR` is the sprite sample); two materials: body
  `u_anchor = (gy, 1.0, enabled, 0)`, shadow `u_anchor = (gz, 1.0, enabled, 1)`,
  `u_ground = (gz,0,0,0)`, `u_view_rect` = relief view rect in screen px. It discards per
  pixel behind terrain; no colour change otherwise.
* **`world_shadow_composite`** — multiply quad spanning the shadow-mask cover rect
  (`u_view_info.xy` mask dims, `.z` light strength, `u_shadow_params` mode/softness/cast
  alpha/cliff flag, `u_relief_rect` = relief view origin+dims in screen px). Needs
  `shadow_mask_tex` (R/G) and `relief_mask_tex` (R). `u_shadow_tint` is the linear multiply
  colour (Bevy derives it from day/night; see `shader_fx.rs` sync).
* **`world_terrain_relief_mask`** — offscreen SubViewport (Rgba8, nearest, clear black,
  same dims as the relief view) with a full-view quad; `u_time_and_screen.zw` = view dims,
  light dir/strength, `u_params.x` = max height (currently unused by body). Output feeds
  `shadow_composite.relief_mask_tex`.
* **`world_terrain_relief`** — surface overlay under every sprite (full view, `params.x = 1`,
  `params.y = 0`, `params.z/w` = view origin in screen px for the world-locked dither);
  needs the relief view texture (`world_tex`) and a placeholder for the unused
  `shadow_mask_tex`. `u_params.y` non-zero is the legacy hidden shadow pass (discards).
* **`world_weather_flash`** — full-view multiply quad on top; `u_flash.x` 0..0.34.
* **`world_weather_ground`** — full-view premultiplied quad above terrain / below water
  overlay; world-anchored via `world_position`; `u_weather = (wetness, snow_cover, dust,
  rain)`, `u_mood.y` = twilight, `u_time_view` = (t, view_w_world_px, view_h_world_px, zoom).
* **`world_weather_overlay`** — two premultiplied quads at camera: fog pass
  (`u_mood_pass.w = 0`, below night tint) and air pass (`w = 1`, above night tint), each
  with its own material; `u_precip`, `u_air`, `u_surface`, `u_lightning`, `u_mood_pass`,
  `u_fog_tint`, `u_leaf_a/b` as in the table. Weather constants from `weather.rs`
  (sRGB palette, lightning flash max) can be reused; `u_lightning.x/.y/.z` draw the bolt.
* **`world_water`** — full-view alpha-blended quad (same placement/UV as `water_pixel`):
  set `u_ambient_and_grid.zw` = view size, `u_world_origin.xy` = view top-left world px,
  `u_flow_params.x = 6`, `u_flow_params.w = seed & 0x3FF`, `u_flow_params.yz = 32, 0.85`,
  `u_sky_params = (1, 0.62, 0.55, 1)`, `u_sky_rot = (1, 0, 1, 0)`. Bind the same six
  textures as the fixed-scene water: scene/meta/flow (view-sized, nearest), sim (half-res,
  nearest), sky (512×256 equirect), and `cloud_tex` = the planar reflection target. Per frame
  update time, char_info/anim, sun_info, sky_mood/wind, world_origin, wake_trail_points,
  weather_params; weather params come from the weather system (rain, snow, wind) and
  default to `(0,0,7,2.5)`.
* **Texel filters:** all data/view textures are nearest (`texelFetch`/snapped); do not set
  Godot texture import mipmaps/filters that override the uniform hints. For images built at
  runtime from raw bytes use `ImageTexture.create_from_image` (default sampler is overridden
  by the hint) and keep data bytes linear (not sRGB-encoded). Sprite/scene art must be
  sRGB-decoded (`source_color`) — in Godot, import them normally so the texture bytes are
  sRGB and the uniform hint decodes them.

## Compile results (Godot 4.8-stable, headless, dummy renderer)

```
OK   water_pixel        20 uniforms
OK   sky_pass            9 uniforms
OK   world_shader       10 uniforms
OK   world_shadow_mask   5 uniforms
OK   night_tint          1 uniforms
OK   world_atmosphere    9 uniforms
OK   world_cloud_shadow  3 uniforms
OK   world_foliage_sway 17 uniforms
OK   world_player_occlusion  4 uniforms
OK   world_shadow_composite  6 uniforms
OK   world_sprite_reflection  5 uniforms
OK   world_sprite_shadow  8 uniforms
OK   world_terrain_relief_mask  4 uniforms
OK   world_terrain_relief  7 uniforms
OK   world_weather_flash  1 uniforms
OK   world_weather_ground  4 uniforms
OK   world_weather_overlay  9 uniforms
OK   world_water        22 uniforms
SHADER CHECK PASS: 18/18 shaders compiled, uniform interface as expected
```

No `SHADER ERROR` lines; exit 0. Clean `/tmp` copy (shaders + `tests/check_shaders.gd` +
minimal `project.godot`) gives the same PASS; a deliberately broken copy exits 1 with
`SHADER CHECK FAILED: 1/18`.

## Manual fixes

None. Everything is emitted by the translator. The non-obvious rules discovered while
compiling are encoded in the translator (world_position varying + vertex(), sample_final_color
→ incoming COLOR, multiple uniform buffers / arrays, `u` literal suffixes, vector comparison
functions, explicit render modes) and guarded by `--all --check` + the headless compile test.
If a future `.wesl` edit uses another Bevy helper (`sprite_fn::...`) or a VertexOutput field
other than `.uv`/`.world_position`, the translator fails with a line-numbered error rather
than silently mis-translating.

## Residual risks / things to verify on first real GPU render

1. **Godot canvas_item has no Max blend** (Bevy `world_sprite_shadow` uses `BlendOperation::
   Max` into the shadow-mask target). The generated shader uses `blend_add`, which into an
   Rgba8 target (saturated 0..1) is close but not identical: overlapping partial emitters
   sum (e.g. 0.5+0.5 → 1.0) where `max` would keep 0.5, so overlaps can come out darker.
   Options: (a) accept the small difference for soft overlaps; (b) emulate max by rendering
   emitters into separate layers/targets and combining with `max()` in a mask-composite
   shader; (c) write a small custom accumulation pass. The shadow mask must be an Rgba8
   (LDR) SubViewport cleared transparent, nearest-filtered. Do not sample it with
   `source_color`.
2. **Reflection target colour space** (`world_water.cloud_tex`): Bevy's reflection target is
   `Rgba8UnormSrgb` (write encodes, sample decodes), so the net look is linear sprite
   colour. The ported `world_sprite_reflection` writes linear colour, and Godot's LDR
   SubViewport stores it raw (measured in 02b). `cloud_tex` is therefore sampled **without**
   `source_color`; render the reflection SubViewport as LDR (or HDR `use_hdr_2d = true`,
   where the hint is ignored) and it matches. If you instead feed an sRGB-encoded image,
   add `source_color` to `cloud_tex`.
3. **`sky_tex` colour space** — same as 02b: our `sky_pass.gdshader` writes linear colour;
   `sky_tex` has no `source_color`. The terrain sky pass's mode-1 cloud-shadow target is
   **512×288** (not the fixed scenes' 480×270); set `sky_pass`'s `u_time_and_mode` and
   `u_map_params` accordingly when rendering the terrain cloud map consumed by
   `world_atmosphere` / `world_cloud_shadow`.
4. **`world_position` coupling** — the varying is computed from the node's `MODEL_MATRIX` and
   `VERTEX`. If an overlay is placed in a screen-fixed `CanvasLayer` at (0,0), or a Sprite2D
   is offset/centered differently than the Bevy quad, world-anchored dithers/weather cells/
   occlusion tests will be locked to the screen or offset. Verify: scroll the camera with the
   weather overlay, cloud shadow, and sprite occlusion on; dither cells and occlusion must
   track the world (single-pixel dots moving with terrain). Also keep the quad's local
   vertex extent equal to the sprite/quad px size (scale the node, don't resize a Sprite2D
   texture to a different pixel scale) so `world_position - (uv-0.5)*quad_w` recovers the
   right `world_base`.
5. **`player_occlusion` needs a textured node** — the source samples the sprite through
   Bevy's `sprite_fn::sample_final_color`; mapped to the fragment's incoming `COLOR` (node
   `TEXTURE` × modulate). On a ColorRect or without a texture, the sprite colour is absent.
   Godot's vertex/modulate + texture sample replaces Bevy's per-instance tint and UV
   transform; Bevy's alpha-cutoff/flip/tiling flags are the node's own settings. Verify the
   explorer's body/shadow use `Sprite2D`/`TextureRect` with the right frame texture and that
   `u_anchor`/`u_view_rect`/`u_ground` are set from the same frame.
6. **Shadow mask target and composite sizes** — `world_sprite_shadow` outputs mask channels
   (R cast, G contact), not a screen colour. Render it into an Rgba8 target (1 texel ≈ 1
   world px, capped at 1024) cleared transparent; `world_shadow_composite` reads it with
   nearest + explicit snapping (`u_view_info.xy` = target dims) and `relief_mask_tex` with
   `u_relief_rect` in screen px. Ensure the shadow camera/quad transform matches the main
   camera's cover rect (Bevy syncs it in `sync_shadow_view`).
7. **Blend modes are baked into each shader file** — use `blend_mul` for cloud_shadow,
   shadow_composite, weather_flash; `blend_premul_alpha` for weather_ground, weather_overlay;
   `blend_disabled` for terrain_relief_mask; plain `blend_mix` for the others. In Godot 4.8
   `blend_mul` is `DST_COLOR, ZERO` on RGB (alpha preserved), matching Bevy Multiply. The
   atmosphere additive pass relies on returning alpha 1.0 under blend_mix; if you override
   the render mode to `blend_add` the shade pass (pass 0) will be wrong.
8. **HDR 2D + bloom** — `world_foliage_sway` (kit/fire emissive cores), `world_atmosphere`
   pass 1, and `world_water`/`foliage` highlight lifts output linear values > 1.0. Without
   HDR 2D these clamp (no bloom), and `source_color` texture decode is bypassed in the LDR
   canvas path (same measurement as 02b). Keep `rendering/viewport/hdr_2d=true`.
9. **Texture formats/sizes** — `sim_tex` is half the view size and sampled with normalized
   UV; `metal`/data textures are raw `Rgba8Unorm` data (never sRGB-decode them). For
   `world_water.scene_tex`, if the Godot terrain canvas is an Image/Viewport texture, make
   sure it holds sRGB-encoded bytes (like Bevy's `Rgba8UnormSrgb`), so `source_color` decode
   gives linear colours; `texelFetch` and `texture` both use the hint.
10. **Uniform arrays** — `u_rock_ramp` (8) and `wake_trail_points` (14) must be set as
    `PackedVector4Array`; `uniform vec4 arr[N]` has no default initializer in GDShader.
    `u_rock_ramp` is all-zero until set; `u_rock_info.x` must be 0 for non-rock props
    (analytic fallback) and >0 with a ramp length for rocks.
11. **Terrain relief kernel cost** — `world_terrain_relief_mask` ray-marches up to 384
    steps/pixel over 480×270 (or larger cover rects); this is the Bevy design and compiles
    fine, but real GPU frame time has not been measured headless. If slow, reduce the step
    cap/adjust cover res; the shader still matches.
12. **Warnings** — `sprite_reflection`/`sprite_shadow` hash function uses `vec3 += scalar`
    (accepted by Godot 4.8 as vector-scalar add); translator prints a benign assignment-type
    warning for those two. No behavioural change.
13. **Godot `texture()` vs explicit LOD** — the translator maps `textureSampleLevel(...,0)`
    to `texture()` consistently with the fixed-scene port; sampler hints have no mipmap
    filter, so mipmapping is off. If a wiring step enables mipmaps on sprite textures,
    sampling could pick a lower mip than WGSL's explicit level 0 (disable mipmaps on pixel
    art imports).
14. **Cloud shadow map size mismatch with fixed scenes** — the existing `sky_pass.gdshader`
    port documented mode 1 at 480×270 for the fixed scenes; the smooth-terrain sky pass uses
    512×288 (`CLOUD_TEX_W/H`) with `map_params = (cover_w, cover_h, 1, 0)` and
    `map_origin = (cam_x, cam_screen_y)`. Set these per use; `world_atmosphere` and
    `world_cloud_shadow` have `u_view_info.xy = (512,288)`.
