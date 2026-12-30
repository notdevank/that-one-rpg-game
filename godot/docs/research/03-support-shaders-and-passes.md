# 03 — Supporting shaders and render-to-texture passes

Status: research done by lead from source reading; no Godot experiments for this memo yet.

## Layer order in Bevy (verified z values)

| z | Layer | Source |
|---|---|---|
| 0 | Water canvas (`WaterPixelMaterial` on a 480×270 quad) — paints terrain + water | `src/water.rs::setup_water_scene` |
| 0.05 | World FX **surface** pass (pass 0): AO, wet/puddle sky reflections, form shading | `WORLD_FX_SURFACE_Z = 0.05`, `src/world_fx.rs:57` |
| 0.5 | Fish canvas (CPU-painted full-canvas texture) | `FISH_CANVAS_Z = 0.5`, `src/waterflock.rs:24` |
| 0.65 | Critters canvas | `CRITTERS_CANVAS_Z = 0.65`, `src/critters.rs:37` |
| 1.05 | Player contact shadow sprite | `src/player.rs:316,328` |
| 1.5 | Player sprite | `src/player.rs:321,333` |
| ~1.6 | Particles (per-particle sprites / atlas; confirm exact z in `src/particles.rs`) | TBD |
| 50 | World FX **shadow** pass (pass 1): shadow-mask composite, cloud shadows, haze — darkens sprites too | `WORLD_FX_SHADOW_Z = 50.0`, `src/world_fx.rs:60` |
| 60 | Night tint overlay (indigo night/twilight, alpha up to 0.76) | `NIGHT_TINT_Z = 60.0`, `src/sky_pass.rs:256` |
| top | HUD (Bevy UI, font 12 px, bottom panel) | `src/hud.rs` |

## Offscreen passes

| Pass | Target | Written by | Consumers |
|---|---|---|---|
| Sky equirect | 512×256 (`SKY_TEX_WIDTH/HEIGHT`, `src/sky_pass.rs:29-30`), **every frame** | `sky_pass.wesl` mode 0 (procedural Rayleigh/Mie sky, sun, moon, stars, cirrus + cumulus; 434 lines) | `water_pixel.wesl` (`sky_reflect`), `world_shader.wesl` (wet/puddle reflections) |
| Cloud shadow map | 480×270 | `sky_pass.wesl` mode 1 — projects the same cumulus field along the active light | `world_shader.wesl` (feathered cloud shadows) |
| World shadow mask | 480×270, R = shadow coverage, G = contact closeness | `world_shadow_mask.wesl` (116 lines) — marches `world_tex` heights along the sun/moon dir + player silhouette (`player_info`) | `world_shader.wesl` (contact-hardening blur + 4-level ordered dither) |

Notes:
- `sky_direction`, `sky_cumulus_density`, `sky_fbm`, `sky_vnoise`, `sky_hg`, `sky_hash21` are
  **mirrored verbatim** inside `water_pixel.wesl` (lines 63-370) since water reflections evaluate the
  sky analytically. The port must keep both copies identical, same as Bevy.
- `world_shader.wesl` (363 lines) is one material rendered twice: `fx_light.w` selects pass 0
  (surface) or pass 1 (shadows). Its inputs: `world_tex` (480×270 RGBA from `WaterSim::world_rgba`:
  height_px, gloss, kind_code, canopy_density), `sky_tex`, `cloud_shadow_tex`, `shadow_mask_tex` +
  6 uniform vec4s (`time_and_screen`, `sun_dir`, `sky_rot`, `pond_bounds`, `fx_strength`, `fx_light`).
- `night_tint.wesl` (47 lines): 3-stop dusk→violet→indigo overlay from `night_factor`/`twilight_factor`.
- World FX are **ON by default** (`WorldFxConfig::default().enabled = true`, toggled with `F`).
  `sky_rot.z` = world-FX active flag into the water shader (disables baked static shadow flags).
- Sky/day-night state (`SkyState`, `src/sky.rs` / `world_fx.rs`): starts at noon-ish daylight
  (`sky_mood = (day 1, twilight 0, night 0, cloud_coverage 0.53)`, sun straight up `(0,1,0)`),
  auto-cycles; keys `[` `]` scrub time, `P` pauses, `\` resets to noon.
- Initial textures (`src/water.rs::setup_water_scene`, ~10318-10507): `terrain_rgba` (480×270 sRGB)
  → scene_tex; `meta` (480×270), `flow` (480×270), `world` (480×270) packed from `WaterSim`;
  `sim` = 240×135 RGBA packed each render sync (`pack_sim_rgba`); `flow` re-uploaded only when
  `beach_wet_dirty || wf_dirty`.

## Godot 4.8 port map

| Bevy layer | Godot node |
|---|---|
| Water canvas quad | `ColorRect`/`TextureRect` 480×270 on `CanvasLayer(layer=0)` with ShaderMaterial (water shader) |
| World FX surface + shadow | Two full-rect `ColorRect`s sharing one `ShaderMaterial` shader; `pass` uniform = 0 / 1; `CanvasLayer(layer=1)` under sprites, `CanvasLayer(layer=5)` above sprites |
| Fish canvas / critters canvas / player / particles | `Sprite2D`/`TextureRect`/`AnimatedSprite2D` on CanvasLayers ordered by the z table above (`CanvasLayer.layer` integer; within a layer `z_index`) |
| Sky pass | `SubViewport` 512×256 (`own_world_2d`, transparent? no — full-screen shader), `ColorRect` with ported `sky_pass` shader, `render_target_update_mode = UPDATE_ALWAYS`; texture read via `get_texture()` |
| Cloud shadow map | `SubViewport` 480×270, same shader with `mode=1`; update every frame with sky (cheap) |
| World shadow mask | `SubViewport` 480×270 with ported `world_shadow_mask` shader; update every frame while FX enabled |
| Night tint | full-rect `ColorRect` with ported `night_tint` shader on its own CanvasLayer above shadow pass and below HUD |
| HUD | `CanvasLayer` with Control nodes, not affected by bloom |

Implementation notes:
- Each SubViewport's `ViewportTexture` can be assigned to a `ShaderMaterial` uniform
  (`sampler2D` with `filter_nearest, repeat_disable`); use `SubViewport.render_target_update_mode`
  to control cadence, and `transparent_bg = false` for the sky/mask (opaque) so no alpha blending
  cost. `SubViewport` size must be fixed (512×256 / 480×270), not tied to window size.
- Uniform updates each frame from GDScript (`ShaderMaterial.set_shader_parameter`) — trivial cost.
- `sky_pass.wesl` shader is a plain full-screen fragment shader: same WGSL→GDShader translation
  rules as memo 02 (it uses an equirect `sky_uv(dir)` output; no textures except cloud atlas which is
  unused now; it reads `time_and_mode.x` etc.).
- `world_shader.wesl` samples 4 textures (3 are ViewportTextures) + `world_tex`; `world_shadow_mask`
  samples `world_tex` + player silhouette. All fine within Godot's texture limits (6 max in any pass).
- **Beach-slice minimum**: water shader + `sky_pass` mode 0 (equirect reflections are ON for Beach,
  strength 0.78) + `world_shader` pass 0/1 + `world_shadow_mask` + `night_tint` are all part of the
  default look (world FX ON, day/night ON at noon). They can be ported in the same pass as the water
  shader since they share the same WGSL→GDShader translator. If time-boxed, the first build can run
  with sky fixed at noon and FX overhead skipped, then enable them before calling the slice done.

## Open items

- Confirm exact z of particles (`src/particles.rs`) while porting.
- Confirm whether `sky_pass` target needs sRGB/linear handling: it renders into an HDR-less texture in
  Bevy (`make_sky_target_image` format check); port as linear data texture (no `source_color`).
