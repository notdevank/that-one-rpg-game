# Weather Rendering & Performance — Research Report

Status: **research only** (2026-12-28). No source files were modified.
Scope: the Rust / Bevy 0.20.1 open-world game (`--bin terrain`, `SmoothTerrainPlugin`), its
480×270 virtual-pixel 2D canvas, custom WESL shader stack and integrated-GPU performance.
Companion briefs: [weather-art-direction.md](weather-art-direction.md) (look, palettes, motion,
craft references) and [weather-biomes-ecology.md](weather-biomes-ecology.md) (weather model,
biomes, ecology, accessibility). This report does **not** replace those; it answers the rendering
and performance questions they leave open and flags where their proposed shader tricks do not
fit the actual Bevy 0.20 overlay pipeline.

**Evidence note.** Code claims cite exact files in this checkout. External claims cite links in
§10; a handful of pages (Godot Shaders, SIGGRAPH PDF) could not be fetched from this environment
(SSRF block / HTTP 403) and are marked *snippet-only* in §10 — their claims are used only when
corroborated by fetched sources or local measurements.

---

## 0. Bottom line

1. **Do it with at most five camera-sized `Material2d` overlay quads (3–4 typically active) and one
   small extension of the existing water/atmosphere shaders — no particle entities, no Hanabi, no
   new offscreen cameras or render targets in v1.** The game already renders six full-view overlay
   quads this way and they are cheap at 480×270 virtual resolution.
2. **Layer them in the existing z stack, not on top of everything:**
   ground wet multiply at **z ≈ 0.05** and ground cover (puddles/snow/splashes) at **z ≈ 0.08**
   (both below water `0.15`, shadow composite `1.0` and sprites `2.3+`); fog at **z = 4.9**
   (below night tint `5.0`, local lights `6.0`, fireflies `6.5`); precipitation + bolt at
   **z = 5.2** (above night tint, self-graded by mood); storm veil + flash lift multiply at
   **z = 5.3**; lightning ground pool inside the existing additive atmosphere pass (z `6.0`).
   HUD is Bevy UI and is never touched. This matches [weather-art-direction.md](weather-art-direction.md) §0.8.
3. **Precipitation is world-anchored in zoom-scaled view coordinates** (`p = world_screen_px × zoom`,
   where the visible p-space is always ≈480×270). This keeps streak density and size constant at
   the 0.5×/1×/1.5×/2× zoom stops while keeping lanes pinned to the world as the camera pans. Ground
   effects (wetness, puddles, snow, splashes, fog banks) stay in true world pixels and sample the
   existing relief view so they sit on the terrain pixel, not on a camera plane.
4. **The art brief's curve-lift flash (`c += g·c·(1−c)·tint`) cannot be done by a plain overlay
   `Material2d` quad** — it has to read the final world colour, which a Material2d pass cannot do.
   For v1 use a **Multiply “exposure-lift” quad with factors slightly above 1** (blue-biased:
   e.g. `(1.10, 1.14, 1.24)` at peak) plus a **local** bolt/pool. That preserves the umber ink
   (dark pixels scale proportionally) and needs no screen read. True curve-lift is a follow-up
   custom post-process, not a prerequisite for shipping lightning.
5. **Keep each weather shader small and separate.** The repo already paid for this lesson:
   `water_pixel.wesl` (4,276 lines) took 10+ seconds to JIT on NVIDIA Vulkan because of dead code,
   which is why `world_water.wesl` exists. Do not stuff rain/snow/fog/lightning into one giant
   shader or into `water_pixel.wesl`.
6. **Use wrapped, f64-derived clocks for every weather uniform, and make the pattern close at the
   wrap.** Bevy's `Globals.time` wraps at 1 hour; the repo's custom `Time::elapsed_secs()` f32 clocks
   do not, and lose sub-pixel precision after hours. Pixel Paw's wind post documents the same
   shader-f32 vs script-f64 problem and wraps at the same point in both.
7. **There is no headless WESL compile check in this checkout** (`naga`, `wesl`, `wgsl-analyzer`
   CLIs are absent; README says the first `--bin terrain` launch is the GPU-pipeline check).
   Verification is: headless ECS/state tests → `TERRAIN_SHOT` capture run (real WESL compile + PNG) →
   `perf_probe` frame-time/GPU pass deltas. Add two small env hooks (`PROBE_WEATHER`,
   `TERRAIN_SHOT_WEATHER`) so these are deterministic.

---

## 1. Ground truth in this codebase

### 1.1 Frame and camera

| Fact | Where |
|---|---|
| Virtual grid **480×270**; window default 960×540, nearest, integer zoom stops **0.5× / 1× / 1.5× / 2×** | `src/smooth_terrain/runtime.rs:85-101` |
| Main camera: `Camera2d`, `Msaa::Off`, `Hdr`, `Tonemapping::KhronosPbrNeutral`, `DebandDither::Enabled`, `Bloom`, `FixedVertical(270)` | `runtime.rs:1436-1451` |
| 1 world unit = 1 virtual pixel at 1×; screen y is down, world y is up: `screen_y = world_y − z`; camera transform is `(snapped_x, −snapped_y)` | `runtime.rs:129-135`, `sky.rs:655-657`, `player_occlusion.wesl` |
| `view_metrics()`: `vis_h = 270 / zoom`, `vis_w = vis_h × aspect`; `cover_*` at the smaller coverage zoom, `cover_w = cover_h × max(aspect, 1)` | `shader_fx.rs:1164-1199` |
| Shaders receive **`in.world_position` in world Y-up coordinates** (mesh2d vertex output, `bevy_sprite_render::mesh2d::vertex_output::VertexOutput`); `in.uv` is the quad’s 0..1 | `bevy_sprite_render-0.20.1/src/mesh2d/vertex_output.wesl`, `mesh2d.wesl` |
| Existing shaders anchor halftone patterns with `wpx = vec2(floor(world_position.x), floor(-world_position.y))` | `atmosphere.wesl:70-71`, `cloud_shadow.wesl`, `terrain_relief.wesl` |

### 1.2 Existing z stack (main 2D camera, larger z drawn later)

| z | What | Source |
|---:|---|---|
| 0.0 | terrain tiles | `runtime` / `relief.rs` docs |
| 0.05–0.10 | **free slot**: ground weather layers (wet multiply, snow/puddle cover) | recommended here |
| 0.15 | water overlay (`WATER_Z`) | `water_world.rs:62` |
| 0.2 | relief surface pass (rock/cliff AO/form; only elevated rock pixels draw) | `relief.rs:60` |
| 0.25 / 0.45 | underwater life / lilies | `water_world.rs` / `world_life` docs |
| 1.0 | shadow composite (Multiply, 4-level Bayer) | `shader_fx.rs:68-70` |
| 2.3–3.0+ | player FX, y-sorted props, world-life, explorer (`SPRITE_Z_BASE = 2.5` + sort) | `runtime.rs:129-135`, `fx.rs:85-92` |
| 4.05 | relief shadow pass | `relief.rs:61-62` |
| 4.3 | cloud-shadow Multiply composite (`CLOUD_Z`) | `sky.rs:50-52` |
| **4.9** | **free slot**: fog / mist bands (below night tint and lights) | recommended here; art brief §0.8 |
| 5.0 | night tint (`NIGHT_Z`), alpha `night*0.72 + tw*0.14`, cap 0.76 | `sky.rs:53-54`, `night_tint.wesl:30-46` |
| **5.2** | **free slot**: rain/snow/bolt (above night tint, self-graded by mood) | recommended here / art brief |
| **5.3** | **free slot**: storm veil + flash exposure multiply (only when active) | recommended here |
| 5.5 / 6.0 | atmosphere shade / additive HDR local lights (glowcap pools, optional rays, bloom cores) | `shader_fx.rs:71-73`, `atmosphere.wesl` |
| 6.5 | HDR fireflies | `sky.rs:55-56` |
| UI | HUD, seed prompt (Bevy UI pass, always above world) | `runtime.rs:1533+` |

The free slots are safe because the existing overlays already prove that order: Multiply passes
(`cloud_shadow.wesl`), additive passes (`atmosphere.wesl`), and alpha-blended passes
(`night_tint.wesl`) all coexist on the same camera.

### 1.3 What already exists that weather must drive (or avoid duplicating)

| System | Key facts / hooks |
|---|---|
| **Sky + cloud shadows** | `SkyState { time_of_day, auto_cycle, day_length_secs 300, scrub_step, cloud_coverage 0.53, cloud_wind (7, 2.5), cloud_time }` in `src/sky_pass.rs:38-66`. Equirect `sky_tex` 512×256 and cloud-shadow map 512×288 rendered by two offscreen cameras; redraw throttled to **20 Hz** and skipped when inputs are steady (`SKY_REDRAW_INTERVAL = 0.05`, `sky.rs:181`, `sync_sky_pass` 556-590). Cloud map uses world anchor `map_origin` = camera ground pos and `map_params.z = 1.0` (`sky.rs:621-622`). Cloud-shadow overlay tint is cool `#9EC2F0` linear `(0.342, 0.539, 0.871)` at strength 0.52/0.78 (`cloud_shadow.wesl`, `shader_fx.rs:553-560`). |
| **Sky pass lighting** | `sky_pass.wesl` computes sun/moon, stars, cirrus, cumulus self-shadowing and silver lining; **`SkyPassUniforms.mood.w` is unused** (`sky_pass.wesl:29-30`, `sky_pass.rs:155-165`). Rainbow/cloud coverage/wind changes automatically propagate to sky and water reflections because water samples the live `sky_tex`. |
| **Terrain relief view** | `TerrainRelief.view_tex()` (`R` = elevation px incl. cliff lip→base, `G` = gloss, **currently 0**, `B` = surface kind 0 ground / 2 rock-cliff, `A` = elevated flag), 1 texel = 1 world px over the **cover rect**; updated whenever camera/zoom/tiles change (`relief.rs:1-27`, `composite_relief_view` 531-654, `view_rect()` 189-198). Painted by `crates/terrain_smooth/src/paint.rs:2068-2072`, `2141-2144` (water pixels are terrain ground underneath, which is why the below-water z trick works). Tests check R/B/A, not G (`relief.rs:786-820`). |
| **Water (open world)** | `world_water.wesl` + `WaterUniforms` (14 Vec4s, `world_water.rs`/shader top). Uploaded by `sync` at `water_world.rs:2441-2526`: `time_and_params.x` is simulation elapsed, `ambient_and_grid = (swell_amplitude, enabled, view_w, view_h)`, `visual_params = (shore_foam, crest_foam, sparkle_threshold, bayer_dither)`, `sky_mood = (day, tw, night, coverage)`, `world_origin = view top-left world screen px`. **`sky_wind` is declared and uploaded but never read in `world_water.wesl`** (grep: only line 34), unlike the fixed-scene `water_pixel.wesl`. Water z = 0.15. |
| **Atmosphere** | `AtmosphereShadeMaterial` z 5.5 (grade/vignette off by default) and `AtmosphereAddMaterial` z 6.0 (additive, HDR glow cores; `specialize` sets One/One). `AtmosphereUniforms` has 8 Vec4s; `cloud_params.x/y` are unused; glowcap pools use 6-band world-anchored Bayer; `bonfire` fixed lights are parked at −9999. `sync_atmosphere_fx` rewrites uniforms every frame (`shader_fx.rs:2073-2207`). |
| **Foliage / wind** | `FoliageMaterial` per-prop uniforms (`FoliageUniforms`), updated only when packed values change (`sync_prop_shaders` 1493-1700). `wind_disp_px` in `foliage_sway.wesl:113-131` hardcodes `wdir = normalize((0.94, 0.34))` (world Y-up), λ 175/225 px, speeds 52/66 px/s × species freq, gust field λ 380 px drifting 110 px/s. **`time_and_wind.z` (`wind_gust`) is packed but not read**; `fx_flags.w` is unused. The identical `wind_disp` math is **duplicated** in `sprite_shadow.wesl:66-81` and `sprite_reflection.wesl:45-60` — any wind-direction change must be made in all three files. Rust-side gust is a 0.45 Hz sine (`shader_fx.rs:1546`). |
| **Time** | Existing shaders get raw `Time::elapsed_secs()` f32 (or `SkyState.cloud_time`, an accumulating f32) via custom uniforms. Bevy’s built-in `Globals.time` also wraps to 0 after 3600 s (`bevy_render-0.20.1/src/globals.wesl`); none of the repo shaders use it. `Time::elapsed_secs_f64()` exists (`bevy_time-0.20.1/src/time.rs:312`). |
| **Art rules** | No global grade/vignette/painted god rays by default; no ambient motes following the player; crisp palette, world-anchored Bayer dither, 1-px lines, nearest filtering; pre-existing ambient FX API (`fx.rs`) is deliberately not requested by the runtime. See `docs/art-direction.md` and `README.md`. |

### 1.4 Shader / material conventions and Bevy 0.20 facts

- A `Material2d` material is a small `#[derive(Asset, AsBindGroup, TypePath, Clone)]` struct with
  `#[uniform(0)]`, optional `#[texture(1)] #[sampler(2)]`; `impl Material2d` supplies
  `fragment_shader() -> ShaderRef`, `alpha_mode()` (Opaque/Blend), and `specialize()` for custom
  blend state. Existing examples: `SkyPassMaterial`, `NightTintMaterial` (`sky_pass.rs`),
  `ReliefMaterial` (`relief.rs`), `FoliageMaterial`, `Atmosphere*Material`, `CloudShadowMaterial`
  (`shader_fx.rs`). Shaders are `ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("...")).with_source("embedded"))`.
- Blend modes are set on the fragment target in `specialize()`: Multiply uses
  `src=Dst, dst=Zero, Add` (see `CloudShadowMaterial::specialize`, `shader_fx.rs:364-388`);
  additive uses One/One (`AtmosphereAddMaterial`, 440-458).
- All full-view overlays use **one shared 1×1 `Rectangle` mesh** (`FxQuadMesh`, `shader_fx.rs:1109-1113`)
  scaled to `(vis_w, vis_h)` and re-centred on the camera every frame. Camera-relative quads are
  the established pattern; no fullscreen post-process node is involved.
- Shaders are embedded with `embedded_asset!(app, "shaders/x.wesl")`; path helpers use
  `embedded_path!`; registration is made idempotent with a marker resource; plugins guard
  `app.is_plugin_added::<Material2dPlugin<M>>()`. New weather materials must do the same so
  `shader_lab` or repeated plugin adds cannot double-register.
- WESL syntax in use: `import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;` at the top,
  `@group(constants::MATERIAL_BIND_GROUP) @binding(n)`, `textureLoad` for 1:1 view textures,
  `textureSampleLevel(..., 0.0)` for LOD-0 deterministic sampling, `@if(...)` instead of `#ifdef`,
  `.wesl` extension for anything with imports. Bevy 0.20 removed naga_oil; WESL is always on
  ([Bevy 0.20 release notes](https://bevy.org/news/bevy-0-20/), [0.19→0.20 migration](https://bevy.org/learn/migration-guides/0-19-to-0-20/)).
- Bevy 0.20 added `SpriteMaterial` / `MaterialExtension2d` for per-sprite shaders (bindings start
  at 20; the example also pads to 16 bytes under WebGL2 — not relevant to desktop
  [Sprite Material example](https://bevy.org/examples/shaders/sprite-material/)). Keep that for
  optional snow caps/wet sheen **on props** later; weather overlays should stay `Material2d`.

### 1.5 Implementation pitfalls found by reading the code

1. **The curve-lift flash formula needs the scene colour.** `night_tint.wesl` / `cloud_shadow.wesl`
   / `atmosphere.wesl` never sample what is underneath; they only write blend factors/colours.
   A `Material2d` quad has no access to the current render target colour. A true
   `c += g*c*(1-c)*tint` pass therefore requires a final-composite post-process (sample the scene
   colour), not another overlay quad. See §5.
2. **Zoom means different things for air vs ground.** At 0.5× the view spans 960×540 world px, at
   2× only 240×135 world px. Pure world-px precipitation would show 4× more, thinner drops at 0.5×
   and 4× fewer, 4-px-thick drops at 2×. The art brief’s view-scaled rule (§6.2) is the right
   practical call for near-camera precipitation; keep ground/fog in world px so they register to
   terrain. §3 gives a concrete hybrid that still anchors to the world.
3. **Several existing “weather-ish” uniforms are dead ends unless wired end-to-end.**
   `SkyPassUniforms.mood.w`, `FoliageUniforms.time_and_wind.z`, `FoliageUniforms.fx_flags.w`,
   `CloudShadowUniforms.params.w`, `AtmosphereUniforms.cloud_params.x/y` are unused and useful for
   zero-layout-churn prototypes. But `FoliageUniforms` wind direction is hardcoded in *three*
   shaders, and `world_water.wesl` ignores `sky_wind` completely — wiring weather wind requires
   touching those shaders, not just Rust uniforms.
4. **`SkyState` has exhaustive struct literals in tests and `world_fx.rs`** (`sky_pass.rs:470,484,501,518`,
   `world_fx.rs:465,472`). Adding fields breaks them unless updated or using
   `..Default::default()`. Prefer a separate `WeatherState` resource; write only the existing
   `SkyState.cloud_coverage` / `cloud_wind` fields (and, if desired, `mood.w` in the sky material)
   rather than growing `SkyState` for v1.
5. **The 20 Hz sky/cloud redraw throttle makes the sky pass a bad place for fast lightning.** Use it
   only for smoothed storm coverage/wind. Keep the flash envelope in the overlay/lift pass and the
   ground pool in the additive atmosphere pass. If cloud internals must brighten, force
   `sky_cam.is_active` only for a slow (≤20 Hz) storm state change, not for 2–5-frame flashes.
6. **Relief texture handles are swapped on resize/zoom changes.** Any weather material binding
   `TerrainRelief.view_tex()` must follow `view_tex` replacement (same pattern as
   `composite_relief_view` updating every `FoliageMaterial.occlusion_tex`, `relief.rs:556-582`) and
   pass `view_rect()` for the cover-rect→texel mapping; `vis` and `cover` differ while zooming or in
   portrait windows.
7. **The screenshot harness only knows 13 keys.** `dev_screenshot` maps a fixed key list
   (`KeyQ/KeyE/KeyJ/KeyF/KeyG/KeyL/KeyK/KeyO/KeyU/KeyI/KeyZ/KeyT`; `runtime.rs:2966-2983`); new
   weather hotkeys (and env-driven states) must be added there for `TERRAIN_SHOT_KEY`/`ALT` to work.

---

## 2. Recommended pass architecture

Five new full-view quad definitions at most (typically 3–4 active; fog only in fog, lift only in
storms/flashes, and the two ground passes can be merged into one alpha pass if desired), one water
shader extension and one atmosphere-uniform extension. Nothing else changes in the render graph.

| z | Pass / material | Shader | Blend | What it reads | Active when | Purpose |
|---:|---|---|---|---|---|---|
| **0.05** | `WeatherWetMaterial` (quad) | `weather_ground.wesl` (pass 0 or separate file) | **Multiply** (`Dst × Src`) | `relief_view` texture + uniforms; world-px dither | `wetness + frost > 0` | Ground wet darkening, frost film; hidden under water (0.15) and below sprites/shadows |
| **0.08** | `WeatherCoverMaterial` (quad) | `weather_ground.wesl` (pass 1) or `weather_cover.wesl` | **Blend** (premultiplied alpha) | same + `mood`, `puddle/snow/splash` | `puddles + snow + splash > 0` | Puddle “sky-holes”, snow cover, ground splash pixels, puddle rings; below water/props |
| 0.15 | existing `WorldWaterMaterial` | `world_water.wesl` (extended) | existing | new `weather_time` uniform | always drawn | Rain rings on water, heavy-rain dulling of glints; hidden under? no, above ground cover |
| **4.9** | `WeatherFogMaterial` (quad) | `weather_mist.wesl` | Blend (alpha, Bayer-quantized) | `relief_view` for valley/height + uniforms | `fog > 0` | 2–3 low-alpha fog bands, denser in valleys/over water; night tint and glow pools act on it |
| **5.2** | `WeatherAirMaterial` (quad) | `weather_air.wesl` | Blend | uniforms only (no textures) | `rain + snow + bolt > 0` | 3-layer engraved rain/snow streaks, lightning bolt + localized sheet glow; self-graded by mood |
| **5.3** | `WeatherLiftMaterial` (quad) | `weather_lift.wesl` | **Multiply** (`Dst × Src`, factors ≥ 1 allowed on the HDR target) | uniforms only | `storm veil > 0` or flash envelope > 0 | Blue-slate overcast veil; lightning exposure-lift; **not** a curve-lift (see §5) |
| 5.5 / 6.0 | existing atmosphere shade/additive | `atmosphere.wesl` (extended) | existing | new `lightning` Vec4 in `AtmosphereUniforms` | always | Quantized lightning ground pool (+ optional tiny HDR core) at the bolt contact point |
| 6.5 | existing fireflies | — | — | — | — | unchanged (above weather, below HUD) |

Notes:
- **Wet and cover must be two draws if both are wanted with correct blend maths**: a single draw
  cannot both multiply the background and alpha-blend opaque snow/puddles. For an MVP, one
  alpha-blended ground pass with a cool semi-transparent wet tint is acceptable; promote wetness
  to the Multiply pass if A/B captures show milky/desaturated ground. Both are full-view quads at
  480×270 virtual pixels, so the extra draw is cheap.
- **Everything is gated by weather intensity**: spawn the quads and materials once; set
  `Visibility::Hidden` and skip uniform writes when the corresponding intensities are zero. But
  **pre-warm the pipelines** first (draw them at boot with zero intensities for a couple of
  frames, or keep invisible only after the pipeline exists) — otherwise the first rainstorm
  triggers WESL→naga→wgpu pipeline compilation and a visible hitch (see §8).
- **No new offscreen cameras/render targets.** Use the existing relief view for masks. If you
  later need a debug mask image, add a dev-only offscreen target, not a production dependency.
- **UI and sprites are never in the crossfire.** Ground weather at z 0.05–0.10 is under water and
  every prop; fog (4.9) and precipitation (5.2) are alpha/additive over world sprites but under
  Bevy UI; the HUD is unaffected. Snow caps on tree tops/rocks, if added later, belong in
  `foliage_sway.wesl`/sprite materials, never in a screen overlay.

### 2.1 Uniform layout proposal

Keep the repo’s “Vec4-only, 16-byte units” convention. Separate small structs per material are
easier to reason about than one giant struct, but a shared Rust `WeatherFrame` can be packed into
each. Example for the air pass (reference, not compiled):

```wgsl
struct WeatherAirUniforms {
    // (weather_clock 0..3600, view_w_px, view_h_px, zoom)
    time_and_view: vec4<f32>,
    // (rain, snow, storm, fog_veil)
    intensity: vec4<f32>,
    // (wind_screen_x px/s, wind_screen_y_down px/s, flash_global, flash_local)
    wind_flash: vec4<f32>,
    // (day, twilight, night, sun_strength)
    mood: vec4<f32>,
    // (strike_view_px_x, strike_view_px_y_down, seed, age_0..1; age >= 1 = off)
    bolt: vec4<f32>,
    // (cam_x - vis_w/2, cam_screen_y - vis_h/2, vis_w_px, vis_h_px) in screen px, y down
    view_origin: vec4<f32>,
    // (bolt_kind 0=sheet/1=bolt, flash_mode 0 full/1 gentle/2 off, gust_phase 0..1, unused)
    extras: vec4<f32>,
};
```

Ground/cover/fog uniforms add `relief_rect = (origin_x, origin_y, w, h)` (from
`TerrainRelief::view_rect()`), `view_origin`, and `accumulation = (wetness, puddles, snow_cover, frost)`.
The concrete structs should be `#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]` in Rust so
the existing “update only on change” pattern works.

Free existing uniform slots that make a prototype quick (without changing struct sizes):
`SkyPassUniforms.mood.w` = storm 0..1; `CloudShadowUniforms.params.w` = storm; 
`FoliageUniforms.time_and_wind.z` = wind gust and `fx_flags.w` = wetness/snow; 
`AtmosphereUniforms.cloud_params.x/.y` = spare. For production, prefer explicit new fields and
update both Rust and `.wesl` in one commit; shared materials (`AtmosphereUniforms`,
`FoliageUniforms`) are also constructed by `shader_lab`/tests, so keep defaults zero.

---

## 3. Precipitation: screen-space vs world-space, and the concrete cell model

### 3.1 Space choice

| Approach | Pros | Cons for this game | Verdict |
|---|---|---|---|
| **Screen-space** (hash on `in.uv`/viewport px) | simplest, global, trivial pixel sizes | slides with camera → “rain on the glass”; density/size changes wrong with camera motion; breaks the project rule against camera-attached ambience | no |
| **World-px cells** | physically anchored; fixed world density | 0.5×/2× zoom makes drops 4× too dense/thin or sparse/thick; 1 world px = 4×4 output px at 2× | only for ground/fog |
| **World-anchored, zoom-scaled cells** (recommended) | density/size constant at every zoom; panning moves lanes with the world; no entities | needs a zoom uniform; zoom tween re-hashes cells briefly | **yes, near-camera precipitation** |
| **World entities/particles** | per-drop collision/shelter possible; leaves can land | no Hanabi dependency; draw calls/entity overhead; sorting; the project explicitly removed player-following motes; unnecessary at 480×270 | no for v1 |

Sources that agree on the failure mode: rain visible in screen space reads as running down glass
([Gridwright](https://gridwright.store/blog/seamless-weather-2d-games-rain-snow-fog)); fog must read
noise in world space, not UV ([Pixel Dreamer](https://www.pixeldreamerstudio.com/learn/2d-fog-shader-in-godot-4-fog-stuck-to-the-screen-when-the-camera-moves-or-runs-out-at-the-edge-of-the-level-sample-the-world-position/));
Stardew Valley camera-compensates its rain and snow ([decompiled `Game1.cs`](https://github.com/Dannode36/StardewValleyDecompiled/blob/main/Stardew%20Valley/StardewValley/Game1.cs#L13949-L13956),
cited in the craft brief); Pixel Paw explicitly recycles drops in a box around the view and checks
the world cover map ([devlog](https://pixelpawproductions.com/devlog/pixel-art-rain-snow-weather/)).

### 3.2 The zoom-scaled anchor (refines art brief §6.2)

Let `p = vec2(world_x, -world_y) * zoom` (world screen px × smooth zoom; y down). Because
`vis_h = 270 / zoom` and `vis_w = vis_h × aspect`, the visible p-space size is always
`vis_w * zoom × vis_h * zoom = 270*aspect × 270 ≈ 480×270`. Cell sizes and counts in p-space are
therefore the 480×270 values from the art brief at every zoom stop. `view_origin_p = (cam_x − vis_w/2, cam_y − vis_h/2) × zoom`
(here `cam_y` is screen-y down). For a layer with parallax `par ∈ [0.92, 1.0]`:

```wgsl
// p: zoom-scaled world screen px (x right, y down), before any parallax shift
// view_origin_p: (cam_x - vis_w/2, cam_screen_y - vis_h/2) * zoom, in p-space
// q: p relative to the visible view top-left, in virtual px (≈0..480, 0..270)
let q = p - u.view_origin.xy * u.time_and_view.w;     // 0..~480, 0..270
let view_origin_p = u.view_origin.xy * u.time_and_view.w;
let p_layer = q + view_origin_p * par;               // par = 1 world-anchored; 0 screen-fixed
```

`p_layer` is what the cell hash sees. At `par = 1` the lanes pan with the world exactly; at
`par = 0.94` a far layer lags slightly like distant rain. **Vertical drop phase comes from time
and the cell**, not from world y, so the “fall” is independent of camera y; camera x/y motion does
not slide drops sideways. This is the practical compromise that fixes the visible-wrap problem
too.

### 3.3 Cell rain layer (reference WESL, y-down)

```wgsl
fn rain_layer(
    p: vec2<f32>, q: vec2<f32>, t: f32, wind_sx: f32,
    cell: vec2<f32>, period: f32, fall_px_s: f32, len_px: f32,
    density: f32, salt: vec2<f32>,
) -> f32 {
    let id = floor(p / cell);
    let f = p - id * cell;                              // local p-space px 0..cell
    let h0 = hash21(id + salt);
    if (h0 > density) { return 0.0; }                   // density carries intensity
    let h1 = hash21(id + salt + vec2<f32>(3.1, 7.7));
    let h2 = hash21(id + salt + vec2<f32>(11.3, 1.9));
    let phase = fract(h2 + t / period);                 // 0..1 fall cycle
    // Hide the wrap: vanish at the bottom, fade in at the top (no upward snap).
    let fade = smoothstep(0.0, 0.06, phase) * (1.0 - smoothstep(0.90, 1.0, phase));
    // Velocity direction = fall + wind; wind only bends the streak, it does not advect lanes.
    let dir = normalize(vec2<f32>(wind_sx, max(fall_px_s, 1.0)));
    // Keep the WHOLE streak inside its own cell: head y in [len, cell.y], and head x
    // margin = |dir.x| * len so the tail cannot cross a cell edge (no neighbour lookups).
    let dx = dir.x * len_px;
    let x_min = max(0.0, dx);
    let x_max = cell.x + min(0.0, dx);
    let y_local = len_px + phase * max(cell.y - len_px, 0.0);
    let head_cont = id * cell + vec2<f32>(mix(x_min, x_max, h1), y_local);
    let head = floor(head_cont) + vec2<f32>(0.5);       // snap BEFORE shading
    let tail = floor(head_cont - dir * len_px) + vec2<f32>(0.5);
    // Pixel-centre distance to the segment, no anti-aliasing: 1 virtual px wide.
    let c = floor(q) + vec2<f32>(0.5);                  // q is the current virtual pixel
    let ba = head - tail;
    let hproj = clamp(dot(c - tail, ba) / max(dot(ba, ba), 0.0001), 0.0, 1.0);
    let d = length((c - tail) - ba * hproj);
    let on = 1.0 - step(0.58, d);
    // 2-step value ramp, brighter at the head, quantized (keeps pixel-art readability).
    let val = select(0.55, 1.0, hproj > 0.35);
    return on * val * fade;
}
```

Why this shape:
- **One cell lookup per pixel per layer**, no loops over neighbours, no textures => cheap even on
  integrated GPUs. Three unrolled layers compile to a few dozen ALU ops.
- **World-anchored lanes, off-screen-equivalent wrap**: the cell moves with the ground when the
  camera pans; the reset is masked by `fade` (the BigWings “drop fade” idea in
  [par-term `rain.glsl`](https://github.com/paulrobello/par-term/blob/main/shaders/rain.glsl) —
  without it the eye catches the drop sliding back up).
- **Wind only bends the streak**, not the cell x. If you advect cells horizontally, a drop can
  cross into a neighbouring cell and vanish unless you loop over neighbours. Density and slant
  already sell gusts; the shared gust field (§7) can modulate `density` without advecting cells.
- **2-step value** instead of a continuous gradient matches the art brief’s “engraved rain” and
  the project’s crisp palette; avoid `smoothstep` anti-aliasing on streak edges.

Layer parameters (use art brief §5.1 for speeds/lengths; periods chosen to divide 3600 s so the
wrapped clock closes — see §8.4):

| Layer | Cell (p-space px) | Density cap | Period | Resulting fall speed | Length | Slant | Parallax |
|---|---:|---:|---:|---:|---:|---|---:|
| Rain far | 22 × 22 | 0.55 | 0.10 s | ~170 px/s | 3–5 px | 8–14° | 0.94 |
| Rain mid | 26 × 36 | 0.60 | 0.09 s | ~290–320 px/s | 7–10 px | 14–20° | 0.97 |
| Rain near | 44 × 64 | 0.50 | 0.12 s | ~420 px/s | 10–14 px | 18–26° (gusts to 32–38°) | 1.00 |

`density = precip × cap × gust_multiplier` (0.5–1.5×). Do **not** fade per-drop alpha with
intensity; drizzle/rain/downpour differ by how many cells are active and by layer inclusion
(no near layer in drizzle), as in the craft brief and [Squall](https://pangamanstudios.itch.io/squall-weather-fx)
(a blend of screenshot evidence and the construction above; *snippet-only*). The speeds are
`(cell.y − len_px) / period`, and the periods 0.10 / 0.09 / 0.12 s all close at 3600 s
(see §8.4). Screen count at full intensity: far ≈ 268 cells × 0.55 ≈ 147, mid ≈ 139 × 0.6 ≈ 83,
near ≈ 46 × 0.5 ≈ 23; at `precip = 0.55` (rain) ≈ 140 streaks — in the range the art brief targets.

Alpha/colour: use the tokens in art brief §4.2 (e.g. near day `#E6F1FA` alpha 0.55–0.75, far day
`#B4C8DA` alpha 0.25–0.40; dusk/night variants). Keep all weather colours ≤1.0 linear so only
deliberate lightning cores bloom; the HDR camera + bloom threshold 1.0 will otherwise halo every
drop. Composite layers front-to-back or back-to-front consistently; simple max/lerp against
alpha is fine at these low alphas.

### 3.4 Snow layer

Same cell model with slower periods and cell-local sway:

| Layer | Cell (p-space px) | Density cap | Period | Speed | Glyph | Sway/drift |
|---|---:|---:|---:|---:|---|---|
| Snow far | 18 × 18 | 0.55 | 0.50 s | 36 px/s | 1×1 px, dim | ±2–3 px |
| Snow mid | 24 × 24 | 0.50 | 0.40 s | 60 px/s | 1–2 px vertical | ±4–7 px |
| Snow near | 40 × 40 | 0.40 | 0.48 s | 83 px/s | 2×2 or rare plus/cross | bigger sway, wind drift |

```wgsl
let swing = sin(phase * TAU * 1.5 + h1 * TAU) * sway_px * (0.7 + 0.3 * gust);
let head_cont = id * cell + vec2<f32>(clamp(0.12 + 0.76 * h1 + swing / cell.x, 0.05, 0.95), phase) * cell;
let x = floor(head_cont.x);
let y = floor(head_cont.y);
let pix = floor(q);                                     // current virtual pixel
let big = (hash21(id + salt + 5.0) > 0.78);            // 22 % 2×2, 78 % 1×1
let single = (pix.x == x && pix.y == y);
let block = (pix.x >= x - 1.0 && pix.x <= x + 1.0 && pix.y >= y - 1.0 && pix.y <= y + 1.0);
let hit = select(single, block, big);                   // 2×2 near flake, 1×1 otherwise
```

- Most flakes are 1×1; near ones 2×2 or a plus/cross, never >3 px
  ([Pixor](https://pixor.art/learn/pixel-art-snow)). Snow falling straight looks like rain, so
  S-curve sway + shared gust is mandatory; keep turbulence gentle so flakes fall rather than float
  ([Pixel Paw wind post](https://pixelpawproductions.com/devlog/pixel-art-wind-simulation/)).
- **Snow-over-snow rim**: if the pixel’s ground is already snow-covered (sample the snow mask from
  the cover pass or approximate from `snow_cover > 0.6`), give near flakes a 1-px `#BFD8F4` rim or
  pale-blue shadow pixel so white flakes do not vanish (Pixor; art brief §4.3). This can be done
  in the air pass with a relief-texture fetch, at the cost of one nearest `textureLoad` per pixel.
  Alternatively, pass a 1-bit mask texture; v1 can skip the rim and lower near-layer alpha over
  snow.
- Colour: `#FFFFFF` near, `#E8F4FF` mid, `#C9DDF5` far, alpha 0.35–0.95 by layer; night palette
  from art brief §4.3. No HDR.
- Blizzard: same cells at higher density + wind speed/slant, 35–50° slant, optional snow haze in
  the lift pass; avoid more depths.

### 3.5 Ground splashes and puddle rings (cover pass)

Terrain splashes are **scattered by hash at the rain’s density, not tied to individual drops**
(Pixel Paw; this is both cheaper and visually sufficient):

- Cells 16×16 world px (not zoom-scaled; attached to ground), 2–3-frame crown/spray glyph, 3–5 px
  footprint; choose active cells by `hash(cell) < rain * 0.15–0.25`; give each cell a steady local
  beat (period 1.0 s divides 3600) and a random phase; the rain only decides whether a cell’s beat
  fires, **never compute ring age from rain amount** (Pixel Paw: rings raced while rain built up
  because age followed the rain amount). Hold each stage 2 ticks at 60 fps (~8–10 fps).
- Only on ground pixels (`relief.B == 0`), skip cells on snow cover/puddles (puddles get rings),
  cliffs (`B == 2`) and water (hidden by water overlay anyway at z 0.15).
- Fine glyph grammar (2–3 px): stage 0 = 1–2 bright pixels at contact; stage 1 = tiny 3-px crown
  `^` or 3-dot spray; stage 2 = two fading side specks; snow gets an occasional sparse 2-px puff
  instead. Use splash tokens `#CFE4F1` → `#86A5C2` (day) from art brief §4.2.

Puddle rings can reuse the same cell/ring function inside the cover pass (visible because puddles
are drawn there); water rings live in `world_water.wesl` (§3.6). The art brief’s ring grammar:
1 px wide, 3 → 5 → 7 → 9 px, breaking up, stages held ~2 ticks; checkered/dashed 1-px arcs read as
pixel-art ripples, not smooth circles.

### 3.6 Rain rings on open-world water (`world_water.wesl`)

No PDE impulses for individual raindrops — the water shader already computes ripples/foam for the
player; add procedural rings as a colour/foam layer.

**Uniform additions** (append to the end of `WaterUniforms` in `src/smooth_terrain/water_world.rs`
and `shaders/world_water.wesl`, keeping 16-byte alignment):

```wgsl
// (weather_clock 0..3600, rain 0..1, wind_screen_x px/s, wind_screen_y_down px/s)
weather_time: vec4<f32>,
// (storm 0..1, snow_cover 0..1, 0, 0) — reserved for swell/frost tint later
weather_extra: vec4<f32>,
```

The open-world `WaterUniforms` in `water_world.rs`/`world_water.wesl` is separate from the fixed
scene `WaterUniforms` in `water.rs`/`water_pixel.wesl`; adding fields here does not affect
`shader_lab`/fixed water scenes. Keep the values zero-keyed defaults so existing headless water
tests still build materials.

In the water shader, the existing setup already gives `wpos` (world screen px + 0.5), `px_i`,
`wpx_i` and `t` (`world_water.wesl:382-401`). Add a helper after the base water colour and foam
are computed, just before the final `return` (or beside the existing ripple-dash code around line
~600/700):

```wgsl
fn rain_ring(wpx: vec2<f32>, cell_sz: f32, period: f32, t: f32, density: f32, seed: vec2<f32>) -> f32 {
    let cell = floor(wpx / vec2<f32>(cell_sz, cell_sz * 0.72));
    let h = hash21(cell + seed);
    if (h > density) { return 0.0; }
    let ctr = (cell + vec2<f32>(0.25 + 0.5 * hash21(cell + seed + 1.7),
                                 0.25 + 0.5 * hash21(cell + seed + 4.3))) * vec2<f32>(cell_sz, cell_sz * 0.72);
    let phase = fract(hash21(cell + seed + 9.1) + t / period);
    let stage = floor(phase * 4.0);                 // 4 held stages
    let r = 1.5 + stage * 1.0;                      // diameters 3, 5, 7, 9
    let p = floor(wpx) + vec2<f32>(0.5);
    let d = length((p - ctr) / vec2<f32>(1.0, 0.58)); // 3/4-view ellipse
    let ring = 1.0 - step(0.55, abs(d - r));        // 1 px solid; dash it below
    let dash = step(0.25, fract((p.x + p.y) * 0.5) + 0.35 * hash21(cell + seed + 2.2));
    return ring * dash * (1.0 - smoothstep(0.78, 1.0, phase));
}

// in fragment():
let t_r = floor(u.weather_time.x * 8.0) / 8.0;      // 8 fps held stages
var ring = 0.0;
if (u.weather_time.y > 0.01) {
    ring = max(rain_ring(wpx, 18.0, 1.25, t_r, u.weather_time.y * 0.55, vec2<f32>(3.1, 8.7)),
               rain_ring(wpx, 24.0, 1.0, t_r + 0.37, u.weather_time.y * 0.45, vec2<f32>(12.4, 1.9)));
    let ring_col = select(srgb_rgb(176.0, 232.0, 236.0), srgb_rgb(240.0, 253.0, 252.0),
                          hash21(floor(wpx) + vec2<f32>(7.0, 2.0)) > 0.55);
    col = mix(col, ring_col, clamp(ring, 0.0, 1.0) * 0.78);
}
```

- 18/24 px world cells with 0.55/0.45 occupancy caps and `period = 1.25 s / 1.0 s` (both close at
  3600 s: 2880 and 3600 cycles, and are integer multiples of the 8 fps tick). Density = `rain × cap`, so drizzle rings are sparse; no ring age
  depends on rain amount.
- Heavy rain dulls the water’s capillary shimmer/glints rather than adding more; the weather sync
  can safely raise the existing sparkle threshold (`WaterUniforms.visual_params.z =
  cfg.sparkle_threshold + 0.06 * rain`) and scale `ambient_and_grid.x` (ambient swell amplitude)
  by ~`1 + 0.5 * storm` in `water_world.rs` without touching shaders. Keep foam/clipping checks
  in mind; measure.
- **No rain in reflections**: `world_water.wesl` reflections sample the live `sky_tex`, not the
  final scene, so the weather overlay is not mirrored automatically — good. Puddles should use
  palette sky-holes, not scene mirroring (the art brief’s decision; SSR/planar reflection is not
  worth it here and rain mirrored in puddles flickers — Pixel Paw).
- Avoid editing `water_pixel.wesl` for weather; it is the fixed-scene megashader and only the
  open-world `world_water.wesl` is used by `--bin terrain`.

### 3.7 Performance & edge notes for precipitation

- Air pass has **no texture fetches** and no FBM; 3 unrolled cell layers => cheap. Ground/fog passes
  fetch `relief_view` once per pixel (1 `textureLoad`, nearest) and maybe 2–3 noise octaves.
- Do not build a global “precipitation particles” entity pool; the screenshots/craft references
  repeatedly show shader cells + shader splashes are enough at this scale (Pixel Paw moved splashes
  from GPU particles to ground-shader hashes).
- Zoom tween: `zoom` is smoothly interpolated (`rig.smoothed_zoom`), and multiplying world by zoom
  changes cell boundaries during the tween, re-hashing drops briefly. Either accept a sub-second
  reshuffle during the zoom animation or quantize the zoom used for weather to the nearest stop;
  do not use `coverage_zoom` (it can differ from the visible zoom).
- `parallax < 1` layers must still compute `q` in the visible view; far-layer cells that move
  slower than world can appear/disappear at screen edges but are off-screen there.
- Optional `fade_radius` around the player’s view position (art brief §6.2) should only attenuate
  near-layer alpha by ~0.55 inside 18–26 px; it is an alpha guard, not a movement change, and can
  be omitted for v1 to keep weather strictly world-anchored.

---

## 4. Wetness, puddles, snow accumulation

### 4.1 State and timing (owned by `WeatherState`, not by shaders)

Use the companion briefs’ rates so art and code agree: `wetness` rises ~0.05/s at heavy rain and
dries 2–3× slower (clear sun faster than cold shade; frozen below 0 °C); standing water/puddles
start after **60 % wetness** and grow over 60–90 s; `snow_cover` grows in 4 discrete stages over
~90–150 s and melts 1.5–2× slower; `temperature` selects rain/sleet/snow. Shader uniforms should
receive only smoothed values; **no tile rebakes** for weather.

Rendering transitions: quantize with the world-anchored 4×4 Bayer in steps of 0.25 (or 6–8 steps
for finer ramp) and let thresholds sweep across the world, so wetness/snow “dither in” rather than
fading like a video filter. This is also what keeps the `no global grade` rule of
`docs/art-direction.md` intact.

### 4.2 Why a screen-aligned mask pass is the right ground layer here

The art brief offers “world-space decals at terrain height” or “full-view mask pass”. For this
codebase, **the full-view screen-aligned pass is simpler and more accurate**:

- The terrain is painted at screen resolution; the relief view texture is already a 1-texel-per-world-px
  **screen-space** map of the frontmost terrain surface, including `screen_y = world_y − z`.
  Sampling it at the current virtual pixel automatically lands on the correct terrace/wall pixel;
  no per-puddle height projection or sprite/decal spawning is required.
- It is below water (`z 0.15`), below shadow composite (`1.0`) and below every prop/player
  (`2.3+`), so water, sprites, outlines, contact shadows and UI keep their own pixels; only painted
  ground/rock pixels are affected. This is the cleanest answer to “avoid covering sprites/UI”.
- It can be one or two quads at `z 0.05/0.08`, with no persistent entity count and no interaction
  with y-sorting.

Mask lookup (cover-rect mapping; `relief_rect` from `TerrainRelief::view_rect()`):

```wgsl
let px = floor(in.uv * u.view_info.zw);                 // visible virtual px
let wpx = vec2<i32>(i32(px.x + u.view_origin.x), i32(px.y + u.view_origin.y)); // world px, y down
let rel = wpx - vec2<i32>(i32(u.relief_rect.x), i32(u.relief_rect.y));
let dims = vec2<i32>(i32(u.relief_rect.z), i32(u.relief_rect.w));
var terrain = vec4<f32>(0.0);
let inside = rel.x >= 0 && rel.y >= 0 && rel.x < dims.x && rel.y < dims.y;
if (inside) {
    terrain = textureLoad(relief_tex, rel, 0);
}
let elev_px = terrain.r * 255.0;
let kind = terrain.b * 255.0;                          // 0 ground, 2 rock/cliff
let elevated = terrain.a;                             // 0/1 raw
let is_ground = select(0.0, 1.0, inside && kind < 0.5 && elevated < 0.5);
```

`TerrainRelief.view_tex()` is `Rgba8Unorm`; raw channel bytes are `value/255`, which is why the
existing shaders multiply by 255 (`terrain_relief.wesl`, `player_occlusion.wesl`).

### 4.3 Wet film (Multiply pass at z 0.05)

```wgsl
let n = vnoise(vec2<f32>(wpx) * 0.055 + vec2<f32>(3.7, 9.1));
let wet_q = dither_q(u.accumulation.x * is_ground * (0.72 + 0.28 * n), 0.25, bayer4(wpx));
let wet_col = mix(vec3<f32>(0.275, 0.397, 0.604),   // #8FA9CC day (linear)
                  vec3<f32>(0.266, 0.254, 0.479),   // #8D8AB8 dusk
                  clamp(u.mood.y / max(u.mood.y + u.mood.z, 0.001), 0.0, 1.0));
let wet_mul = mix(vec3<f32>(1.0), wet_col, wet_q * 0.25);   // 0.18–0.25 strength per art brief
return vec4<f32>(wet_mul, 1.0);
```

- Multiply blend keeps saturation/hue (art brief §0.3: blue-biased multiply at 0.18–0.25 reads
  −9…−16 % luminance with saturation nearly unchanged; neutral grey multiply or alpha-blending
  toward grey reads muddier). The factor above at 25 % strength gives roughly `#EFEFF5`… tune on
  captures; the exact palette gate/token values are in art brief §4.2.
- On rock pixels (`kind == 2`) use a weaker weight (~0.6) or skip; rock wetness is optional.
- At night this layer is **below** the night tint (z 5.0), so use the day/dusk token and let night
  tint darken it; do not double-apply the night tint (the art brief notes the same for fog).
- Residual wetness after rain: `wetness` decays slowly; the threshold sweep makes small dark spots
  join into an even damp then a sheen, matching Pixel Paw’s staged wetting.

### 4.4 Puddles + snow cover (Blend pass at z 0.08, premultiplied or straight alpha)

Puddles (sky-holes, not real mirrors):
- Mask: irregular low-frequency noise + flat/low ground; `kind == 0` only; reject cliff pixels.
  E.g. `basin = smoothstep(th, th + 0.06, fbm(wpx * 0.04 + 7.3)) * is_ground * (1 - smoothstep(10, 26, elev_px))`
  where `th` falls as `puddle_level` rises; quantize to 4 dither levels. The elevation gate is
  optional; it biases puddles to low ground/valleys. A flatness mask can be baked into the unused
  relief `G` channel later (`bake_tile_relief` currently writes 0; test/format docs must be
  updated in `relief.rs` and `paint.rs`). No per-pixel neighbour loads are needed for v1.
- Body: ground-coloured “hole” = local ground palette one step darker + a little sky, e.g. per art
  brief `ground × 0.76` mixed 14–18 % toward `#9DB8D2`; 1-px broken rim `#B7D3E6` at alpha ~0.30;
  a 2–4 px horizontal glint dash at the top edge coloured by day/dusk/night (`#E3F2FB` /
  `#F3D6B8` / `#9CB8F0`), flicker held 4–6 frames. Because we cannot sample the ground colour
  through an alpha pass without a scene read, the palette version uses a semi-opaque cool
  “sky-hole” colour (alpha ~0.85) inside puddle pixels; this is what the art brief’s flat-palette
  puddles describe anyway. If a truer reflection is wanted, bind `TerrainSky::sky_tex()` and
  approximate a reflection direction (no scene SSR); that adds one texture bind and ray maths.
- Rings: reuse the ring logic from §3.5/3.6 inside the cover pass, gated by `puddle` and `rain`.
- Standing water should not appear at every wet pixel: start at wetness ≥ 0.55–0.6 and let
  `puddle_level` grow; at high level and heavy rain the art brief allows omitting the rim.

Snow cover:
- Mask: up-facing ground only (`kind == 0`, `elevated == 0`); `collect = 0.55 + 0.45 *
  fbm(wpx * 0.03 + 11.0)` biased down on slopes (cliff kind excluded); `stage = snow_cover * 4.0`
  quantized via dither; snow alpha = `dither_q(collect * snow_cover, 0.25, bayer4(wpx))` clamped to
  ~0.85–0.92 so turf/ground detail remains. Use the art brief’s `snow_lit/body/shade/deep` tokens
  (`#EFF5FA / #D6E3F0 / #A9C0DE / #7E99C0`) and the existing SnowyAlpine ramp
  (`BiomeDef` snow `[240,246,252]`…, `biome.rs:640-658`) for already-snowy biomes; never a flat
  pure-white full-screen fill.
- 4 stages over time; no alpha fade between stages, just the threshold sweep. Keep snow cover
  restricted to biomes that can hold snow via `WeatherState` gating (art/ecology briefs), not in
  the shader.
- Snowflakes on snow: air pass may sample the same snow mask to add the `#BFD8F4` rim (§3.4).
- Frost is the same idea as snow at low coverage, on up-facing rock/ground (`kind 0` or elevated
  rock tops when cold and clear): a pale blue-white 1-px/high-threshold dither film in the cover
  pass (`frost` field of `accumulation`), never a full-screen white multiply; it can share the snow
  shader and needs no separate pass. It clears faster than snow (sun/warmth) and reads as rime
  along silhouette tops if prop shaders later add a top-edge cap.

Ground splash glyphs: same pass; skip where `snow_q > 0.4` or puddle > 0.4, and since it is below
water it never lands on open water. Water/puddle surfaces use rings instead.

### 4.5 What about sprites, roofs, canopy shelter, and UI?

- **Sprites/UI:** untouched by design (z below water/props; HUD separate UI pass). Wet/snow tint on
  props is optional and belongs in `foliage_sway.wesl` (e.g. reuse unused `fx_flags.w`/
  `time_and_wind.z` or add a `weather` Vec4 at the end of `FoliageUniforms`; the component already
  packs per-prop uniforms and skips off-screen props). Art/ecology briefs propose darkening props
  ~12 % and snow caps on top edges; a cheap implementation uses the existing alpha-occupancy probes
  in the foliage shader to find top edges, or separate pre-baked cap overlays. Not P0.
- **Roofs/canopy cover map:** there is no cover map in the smooth-terrain pipeline and no building
  system yet. Do not build one for v1. Ground under tree canopies will wet/snow; canopy sprites
  hide most of it, and it reads acceptably. Rain streaks draw above all props regardless of
  roofing (no indoor spaces exist yet). If buildings arrive, a 512² top-down cover map (height /
  shelter mask) rendered only when the view moves far is the proven approach (Pixel Paw;
  `weather-effects.md`), but it is a separate feature with its own offscreen target and caching.
- **Player readability:** contact shadows at z 1.0 draw **above** ground weather, so characters
  stay grounded on wet/snowy ground; outlines on sprites are never touched.

---

## 5. Lightning

### 5.1 What can and cannot be done with Material2d overlays

The art brief’s measurements correctly reject additive white for full-screen flash (it lifts the
umber ink toward blue-grey) and prefer `c += g·c·(1−c)·tint` (`curve-lift`). That formula reads the
current linear colour `c`. **A `Material2d` overlay quad cannot read the colour already rendered
under it.** Therefore:

| Option | Feasibility in Bevy 0.20 / this pipeline | Recommendation |
|---|---|---|
| A. True curve-lift on the final composite | Requires an offscreen main-scene target + final post-process pass that samples it, or a custom render-world system that samples the camera colour. That is a render-architecture change beyond the current overlay stack. | **Not v1.** Keep as a follow-up if flash A/B shows outlines are still not preserved. |
| B. Multiply “exposure-lift” quad (factor ≥ 1, blue-biased) at z 5.3 | Uses the exact `CloudShadowMaterial` Multiply blend pattern; HDR main target allows Src > 1; black stays black, so umber ink lifts proportionally rather than washing toward grey. E.g. `factor = 1 + flash * (0.10, 0.14, 0.24)` at peak. No scene read. | **Yes for v1.** Keep factors modest (≤ ~1.2 per channel) so highlights do not clip; verify p99 flash frames by capture. |
| C. Low additive flash (screen/mix-to-white) | Easy, but lifts near-black ink unevenly and can wash outlines; restrictive cap ≤0.04–0.06 for ≤2 frames per art brief. | Fallback only; never the main flash. |
| D. Localized only (bolt + ground pool + cloud edge) | Fully feasible: air pass (5.2) and additive atmosphere pass (6.0). Keeps high-contrast area small; best photosensitivity profile. | **Always include**; with “Reduce flashes”, D is all that remains. |

So the practical flash stack is: **B (global, modest, blue-biased multiply) + D (local bolt, local
quantized pool, optional cloud-edge glow)**. No white rectangle, no additive full-screen flash.

### 5.2 Local bolt (air pass, z 5.2)

Use a **shader-jag polyline**, not generated geometry/entities (zero draw calls, zero mesh/atlas):

```wgsl
fn bolt_x(y_norm: f32, x0: f32, seed: f32) -> f32 {
    // y_norm 0 at top of view .. 1 at strike row (y down); branches die out downward.
    let t = clamp(y_norm, 0.0, 1.0);
    let jag = 0.045 * sin(t * 12.0 + seed * 13.7)
            + 0.022 * sin(t * 31.0 - seed * 27.3)
            + 0.010 * sin(t * 79.0 + seed * 43.1);
    return x0 + jag * (1.0 - t) * (1.0 - t);            // anchored at the strike, jagged upward
}

fn bolt_pixel(q: vec2<f32>, vis: vec2<f32>, strike: vec2<f32>, seed: f32, age: f32) -> vec2<f32> {
    // q in virtual px, y down. Returns (core, halo).
    if (age < 0.0 || age > 1.0) { return vec2<f32>(0.0); }
    let y01 = clamp(q.y / max(strike.y, 1.0), 0.0, 1.0);
    let x_main = bolt_x(y01, strike.x / vis.x, seed) * vis.x;
    let d_main = abs(q.x + 0.5 - x_main);
    let trunk = smoothstep(0.0, 0.04, q.y / vis.y)
              * (1.0 - smoothstep(strike.y - 2.0, strike.y + 1.0, q.y));
    // One fork: offset grows downward from fork row to the strike; pick side from seed.
    let side = select(-1.0, 1.0, fract(seed * 7.3) > 0.5);
    let fork_y = 0.42;
    let x_fork_0 = bolt_x(fork_y, strike.x / vis.x, seed) * vis.x;
    let x_fork = x_fork_0 + side * (q.y - fork_y * strike.y) * 0.34
               + 1.5 * sin(q.y * 0.42 + seed * 19.0);
    let d_fork = abs(q.x + 0.5 - x_fork);
    let fork = smoothstep(fork_y * strike.y - 1.0, fork_y * strike.y + 1.0, q.y)
             * (1.0 - smoothstep(strike.y - 8.0, strike.y - 2.0, q.y));
    // 1-px core: threshold on pixel-centre distance; halo only for glow.
    let core = max(step(d_main, 0.75) * trunk, step(d_fork, 0.65) * fork);
    let halo = exp(-min(d_main, d_fork) * 0.35) * 0.10;
    return vec2<f32>(core, halo) * (1.0 - smoothstep(0.75, 1.0, age));
}
```

- Strike point in world coords: choose `strike.x` inside the visible view (not on the explorer in
  v1; the ecology brief bans ground strikes on the player), `strike.y` between ~45 % and 90 % of
  the view height, converted to the air pass’s view px. Keep anchor in world screen px so the bolt
  stays on its ground point while the camera moves during its <0.4 s life — i.e. the Rust sync
  recomputes `bolt.xy = (world_strike − view_origin)` each frame; if the point scrolls off-view,
  end the local bolt and keep only the global/local-glow envelope.
- Composite: add the HDR-ish core (`bolt_core` white, optionally 1.05–1.15 for a tiny bloom),
  inner `#D7DEFF`, halo `#93A5F2` at low alpha (art brief §4.5); 1-px core, never 2-px wide at
  480×270; optional second short branch with fewer steps. Distant “sheet” lightning has no bolt:
  just a localized cool cloud glow near the top + the global lift pulse.
- For a **true pixel-art bolt glyph** (8 frames at 12–15 fps, recursive midpoint displacement,
  2–3 px segments), use a CPU-generated list of pixel offsets per strike and pass up to e.g. 32
  points in a `[Vec4; 32]` uniform array (`Vec4`, not `[f32; 4]`; see `WakeTrailUniforms` comment in
  `water_world.rs:120-130`), or upload a tiny 64×128 alpha texture; the sine-jag shader is cheaper
  and already reads as pixel lightning when thresholded to 1-px. Choose one, not both.

### 5.3 Local ground pool (atmosphere additive pass, z 6.0)

Extend `AtmosphereUniforms` with e.g. `lightning: Vec4` = `(world_x_screen, world_y_screen, radius,
strength)` and `lightning_color` or pack the flash level into `bonfire.w`? Better an explicit
`lightning: Vec4` plus color `#AEBDFF` as a shader constant; update `sync_atmosphere_fx` and
`atmosphere.wesl` additive pass:

```wgsl
let lq = length(px - u.lightning.xy);
let lfall = pow(clamp(1.0 - lq / max(u.lightning.z, 1.0), 0.0, 1.0), 2.0);
let lpool = quantize_dither(lfall, 6.0, wpx) * u.lightning.w;
add += vec3<f32>(0.423, 0.509, 1.0) * lpool * 0.22;   // #AEBDFF linear, strength tuned day/night
```

- Radius 44–64 px, 6-band `quantize_dither` (same light language as glowcaps; no new style),
  strength ~0.10–0.16 day / 0.18–0.26 night (art brief §5.4); lifetime follows the flash envelope
  + ~6-frame decay. Optional tiny HDR contact core ≤1.2, 3–4 px, brief (only tiny cores bloom).
- Warm pools (glowcaps, future lanterns) are additional terms and are never removed by lightning;
  lightning adds cool light only.
- `AtmosphereUniforms` is shared by both atmosphere materials and constructed in `shader_fx.rs`
  (sync + defaults) and possibly tests; add the field with `Default` zero and update both Rust
  construction sites in sync.

### 5.4 Cadence, coordination and photosensitivity

- **Only when storm is mature**: `storm ≥ ~0.6`, `cloud ≥ 0.75`, `rain ≥ 0.3`, active for >15 s
  (ecology brief §2.9: gate lightning on Thunderstorm, max 1 flash per 3 s, default target
  1 per 5–12 s). No lightning in Clear/Fair/Fog/Snow/Blur.
- **Gap**: random `lerp(14 s, 4 s, storm)` with ±25 % jitter, hard minimum gap 2.5–3 s between
  clusters; one cluster per strike. Art brief §5.4 suggests 6–18 s gaps and ≤3 full-screen jumps
  per 2 s; the actual target should be far below the legal cap (~1 cluster per 5+ s).
- **Envelope** (Rust-owned, not shader time): a localized double stroke ~40–90 ms apart (0.6–9 km
  distant strikes mostly; 3–4 return strokes 40–100 ms apart is the physical reference
  [FLightningStrike docs](https://mowoengine.com/docs/api/game/flightningstrike); Rakov & Uman via
  the weather-effects doc) — but **the full-screen lift must be a single smooth pulse**, not a
  double flicker, to keep large-area luminance flashes ≤1 per cluster; total cluster ≤0.4 s:
  rise 1–2 frames, hold 2–3, decay 8–12 frames (~60 fps), local bolt/glow may have the second
  stroke. Phaser’s example uses `flash=1.0`, reload to 0.85 after 0.14 s, decay 2.75/s, next strike
  2.2–3.6 s ([Stormy Lightning Clouds](https://phaser.io/oss/examples/v4.3.0/game%20objects/shader/view/stormy-lightning-clouds));
  ours should be slower and rarer because the whole frame is affected.
- **Photosensitivity hard limits**: a general flash is a pair of opposing relative-luminance
  changes ≥10 % with darker value <0.80; failure when >~3/s and area ≥~20–25 % of screen
  ([XAG 118](https://learn.microsoft.com/en-us/xbox/accessibility/xbox-accessibility-guidelines/118),
  [WCAG 2.3.1](https://w3c.github.io/wcag21/understanding/three-flashes-or-below-threshold),
  [Game Accessibility Guidelines](https://gameaccessibilityguidelines.com/avoid-flickering-images-and-repetitive-patterns/)).
  Some people are sensitive below 3 Hz; 5–30 Hz is most provocative
  ([MDN](https://developer.mozilla.org/en-US/docs/Web/Accessibility/Guides/Seizure_disorders)).
  Red flashes are stricter. Therefore:
  - blue-white only (`#BFCBFF` tint), never saturated red;
  - global lift rare (one pulse per cluster, min gap ≥2.5 s; target ≥5 s), kept below a
    measured ~10 % mean-luminance change on the final tonemapped frame (verify with captures);
  - high-contrast flicker confined to the thin bolt + 44–64 px pool + a small cloud edge
    (<~20 % screen area), and even that uses ≤2 strokes per cluster;
  - `Reduce flashes` option: global lift **off** (strength = 0), bolt + pool only, gap ×2; label it
    “Lightning flashes: Full / Gentle / Off” — never call any setting “epilepsy safe” (GAG).
    “Gentle” is the ecology brief’s recommended default;
  - no camera shake on lightning in v1 (ecology brief); weather state, HUD label/icon and cloud
    darkening carry the cue without relying on lightning or sound.
- **No audio**: thunder-less. Lightning is purely visual, so keep the non-flash cues (dark storm
  sky, strong rain, wind, HUD weather badge) sufficient; never make a gameplay event depend on
  seeing a flash.
- **Do not force `sky_pass` redraw at flash frequency**: storm cloud coverage/wind changes already
  trigger the sky pass at up to 20 Hz; leave flashes to the 5.2/5.3/6.0 passes. If the sky/cloud
  colours should be storm-dark, implement it via a smoothly changing `storm` factor (e.g.
  `SkyPassUniforms.mood.w`) and cloud overlay tint, not per-flash redraws.

### 5.5 Reference Rust state machine (shape, not final code)

```rust
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlashMode { Full, Gentle, Off }

#[derive(Default)]
pub struct Lightning {
    pub mode: FlashMode,          // Gentle default
    next_at: f64,                 // f64 clock (Time<Real>::elapsed_secs_f64)
    last_start: f64,
    active: Option<Strike>,       // removed after 0.45 s
    seed: u32,                    // deterministic splitmix/PCG, no rand feature needed
}
pub struct Strike {
    start: f64, world: Vec2, seed: f32, gain: f32, sheet: bool, strokes: u8,
}

fn step(w: &Weather, lt: &mut Lightning, now: f64, view: &WeatherView) {
    let want = lt.mode != FlashMode::Off && w.storm > 0.6 && w.cloud > 0.75 && w.rain > 0.3;
    if !want { lt.active = None; return; }
    if lt.active.is_none() && now >= lt.next_at && now - lt.last_start >= 2.5 {
        let gain = (0.55 + 0.45 * w.storm) * (1.0 - 0.65 * w.day); // dimmer by day
        let sheet = random01(&mut lt.seed) < 0.55;
        // choose world pos inside the visible rect (no strikes on the explorer); sheet = none
        lt.active = Some(Strike { start: now, .. });
        lt.last_start = now;
        lt.next_at = now + (14.0 - 10.0 * w.storm) * (0.75 + 0.5 * random01(&mut lt.seed));
    }
    if lt.active.as_ref().is_some_and(|s| now - s.start > 0.45) { lt.active = None; }
}

// envelope split for shaders:
// local = two ~45 ms-decay strokes 55 ms apart (bolt/glow only); global = single smooth pulse
// gentle mode multiplies global by 0.25 and enforces gap >= 5 s; off = both 0.
```

Store `Strike` in `WeatherState`/`Lightning` and pack (`bolt` vec4 + `flash_global/flash_local`
into the air/lift/atmosphere uniforms) each frame. Because the state is deterministic from seed +
time + weather, headless tests can assert gaps/max flashes per second/gating; no GPU needed.

---

## 6. Fog / mist / haze

### 6.1 Pass and world anchoring (z 4.9)

Use one alpha-blended quad at z 4.9, no new textures; it sits below night tint 5.0, atmosphere
shade/additive and fireflies, so:

- night tint automatically makes fog indigo at night (use day/dusk fog colours and let night tint
  do the work — art brief §4.4);
- local glow pools and fireflies render over the fog, keeping warm lights warm and readable;
- sprites/props are under the fog (it is a veil over the world). That is why the art brief keeps
  its alpha low (2–3 bands, ≤0.18–0.22 each, cumulative ≤~0.30) and quantizes it with the Bayer
  matrix: over sprites it must read as a thin pixel-art mist band, not a grey sheet.

Unlike precipitation, fog **is sampled in true world px** (`wpx`), so a fog bank occupies the same
world pixels at every zoom and grows with zoom like the terrain. The pass follows the camera quad
but reads noise at `(wpx - wind * t)/λ`; this is exactly the world-position recipe measured in
[Pixel Dreamer’s fog test](https://www.pixeldreamerstudio.com/learn/2d-fog-shader-in-godot-4-fog-stuck-to-the-screen-when-the-camera-moves-or-runs-out-at-the-edge-of-the-level-sample-the-world-position/)
(UV fog moved 0 px when the camera panned 200 px; world-origin fog moved 200 px and grew 2× on a
2× zoom), and what Gridwright means by world space vs. screen space.

```wgsl
// 2–3 stretched noise ridges; all world-anchored, slow drift (3–12 px/s), stepped 8–10 fps.
fn fog_band(world_screen: vec2<f32>, t: f32, wind: vec2<f32>, lambda: f32, speed: f32, seed: vec2<f32>) -> f32 {
    let p = (world_screen - wind * t * speed) / vec2<f32>(lambda, lambda * 0.42) + seed;
    // 1 value-noise octave + a lower-frequency warp is enough; keep it 2 octaves max.
    let n = vnoise(p) * 0.7 + vnoise(p * 2.03 + vec2<f32>(13.7, 4.1)) * 0.3;
    return n;
}
```

- Band wavelengths 120–220 px, thickness 24–64 px (art brief §4.4); two layers at different speeds
  (e.g. 5–8 px/s and 10–14 px/s) hide repetition; no full-screen uniform alpha sheet and no
  fog wavelength tied to precipitation. Per-band peak alpha 0.18–0.22; quantize
  `fog_weight * band` with `quantize_dither(..., 4.0, bayer4(wpx))` (4 levels) and blend with a
  colour chosen by normalized day/twilight/night weights from `mood` (`#C7D5D4` day, `#D8CBC6`
  morning, `#B6A6BE` dusk, marsh `#AEC4B0`, alpine `#C9D8E4`; let night tint handle night).
- **Height/valley fog**: sample the relief view at `wpx` (same mapping as §4.2) and multiply
  density by `valley = 1 - smoothstep(low, low + 48, elev_px)` for low-lying valley/water fog
  (water pixels are low elevation, so fog gathers over water too). For alpine “cloud cap” later,
  invert the mask (`elev > high`). Keep this optional via a `fog_params` uniform so marsh/low fog
  doesn’t require climbing every peak. If the relief texture isn’t available, fall back to
  noise-only bands.
- **Keep the bottom 8–12 px of the view clear** (art brief §4.4) if the HUD lower edge or player
  feet get swallowed; easiest via a vertical fade uniform/mask, not another pass.
- **Failure mode**: Pixel Paw removed fog after three attempts because it “always read as big
  shapes sitting over the scene.” Treat fog as optional: ship it behind the `fog` intensity,
  A/B it at marsh dawn, moonlit night and open meadow; if it blobs, lower contrast, raise dither
  steps / reduce band count before adding more noise.
- **Interaction with atmosphere/water**: storm cloud coverage automatically dims god rays via the
  cloud occupancy sample in `atmosphere.wesl` (rays off by default anyway); heavy rain can add a
  low mist pass but v1 doesn’t need an air veil in fog. Water receives fog from the same z 4.9
  quad; no water-shader fog needed. Don’t double blend fog into the water shader.
- Fog uniform: `(fog_weight, valley_top_px, valley_depth_px, cumulative_cap)`, plus colours/mood
  and clock; no texture beyond relief view. Since fog drift wraps at 3600 s and procedural noise
  isn’t periodic, either (a) accept a tiny one-frame reshuffle at the hour wrap (fog is low-contrast
  and slow, so this is far less visible than in rain), (b) make the noise lattice periodic in
  world cells (hash `cell mod P`) and pick speeds so `wind * 3600` lands on whole lattice periods,
  or (c) use separate wrapped clocks per band chosen so patterns close. Option (b) is cleanest if
  fog is kept long-term; option (a) is acceptable for a first pass.

### 6.3 Distance haze / desaturation (and why not to use a flat filter)

This camera is orthographic top-down 3/4: there is no built-in perspective distance, and a
screen-wide desaturation/grade is explicitly against the project art contract (the existing
`grade` pass is off by default for that reason). Treat “distance haze” as a **structured, low-alpha
atmosphere cue**, not a filter:

- **Storm/overcast air veil**: the Multiply pass at z 5.3 (`#7F8FAF` at ~0.08–0.12 day) cools and
  dims the entire scene while preserving hue ratios and ink; this is the main storm-haze voice.
  Keep it below ~0.12–0.14 or the palette turns slate-grey.
- **Directional haze band**: if a distance cue is desired, derive fog/haze density from **up-screen
  position and elevation** (higher screen rows are “farther”; valleys are lower) using the same fog
  shader, with a cooler/more muted palette and ≤0.10 additional alpha. It must stay spatially
  varying (noise/elevation bands) and be A/B tested; never a uniform flat multiply of >0.15.
- **Do not desaturate via mixing toward grey**: use a blue-biased cool multiply or the fog tokens
  (`#C7D5D4`, `#C9D8E4`, etc.) through the Bayer dither. Warm glowcaps/lanterns/fireflies stay
  warm and render above/through it, so the cozy-fantasy contrast survives.
- **Performance**: this is just the fog or lift pass with different uniforms, not another pass.

---

## 7. Wind, storms and coupling to existing systems

### 7.1 One wind source

`WeatherState` owns smoothed `(wind_strength 0..3, wind_dir unit_vec2 world Y-up, wind_gust 0.5..1.5)`.
Everything reads it:

- **Foliage/shadow/reflection**: extend the packing in `sync_prop_shaders`; pass effective
  `sway_wind = (cfg.wind_strength * (0.35 + 1.65 * weather.wind)).clamp(0.0, 3.0)` (manual Y/M
  remains a master multiplier; ecology brief §2.10), plus wind direction/gust. Update
  `wind_disp_px` in `foliage_sway.wesl` and the two duplicate `wind_disp_x` copies in
  `sprite_shadow.wesl` / `sprite_reflection.wesl` to use the incoming direction instead of the
  hardcoded `(0.94, 0.34)`; keep all three formulas identical, including the inverted-pendulum
  `disp.y` term and the reflection/shadow phases, or shadow/reflection will desync from the sprite.
  Existing `time_and_wind.z` (`wind_gust`) can carry a gust without layout churn, but the shader
  needs the direction; a new trailing Vec4 `weather_wind` is clearer.
- **Gust phase & precision**: Pixel Paw advects gust bands by **accumulated wind distance** (not
  `t × speed` so bands don’t jump when wind speed changes) and wraps the distance at the same
  point in CPU f64 and GPU f32. The current repo formula (`gp = world_base/380 - wdir*(t*110/380)`,
  `sin(t*0.45)` in Rust) is speed-fixed; for weather, either keep it (simple; rain slant/density
  use its output) or accumulate `gust_distance` in f64 and pass a wrapped `(distance mod L)` so
  weather gust pulses match foliage and survive hours of play. Shader f32 vs CPU f64 must wrap at
  the same value (Pixel Paw’s exact warning).
- **Rain/snow/fog**: slant = `atan(wind.x / fall_speed)`, snow gain stronger (lighter flakes),
  fog drift uses the same wind vector scaled ~5–14 px/s; gusts pulse rain density 0.5–1.5× rather
  than fading alpha.
- **Water**: open-world `world_water.wesl` currently ignores wind for waves/reflections (only the
  fixed scenes read `sky_wind`). Weather can (a) overwrite `SkyState.cloud_wind` so clouds and
  cloud-shadow map drift faster, (b) scale existing `ambient_swell_amplitude` in the uniform sync
  by `1 + 0.4–0.7 * storm` and lower the sparkle threshold as rain rises, and (c) add rain rings
  (§3.6). True wind-wave shading in `world_water.wesl` would be a new feature; don’t gate weather
  on it.

### 7.2 Storm palette and cloud coordination

Drive these from `WeatherState` (smoothed over 4–8 s; never jump):

| Target | Current owner | Weather change |
|---|---|---|
| `SkyState.cloud_coverage` | default 0.53 | climb toward 0.8–0.9 in storm; sky pass and cloud map both consume it (cloud map coverage is `coverage * 0.55` in `sky_pass.wesl:390`) |
| `SkyState.cloud_wind` | (7, 2.5) | `wind_dir * (4 + 9*wind)` world units/s; existing `sync_sky_pass` triggers redraws on changes >0.05 when 20 Hz throttle allows |
| Sky colours/discs | `sky_pass.wesl` | add `storm` (e.g. `mood.w`) to darken cloud tops/bottoms, horizon haze and stars; dim sun/moon disc visibility as coverage rises; this also updates water reflections for free because water samples `sky_tex` |
| Cloud overlay | `cloud_shadow.wesl` | `CloudShadowUniforms.params.w` = storm; lerp multiply tint `#9EC2F0` → `#7E8EAB` (linear `(0.209, 0.270, 0.407)`), per art brief. **Watch coverage**: at coverage 0.9 the cloud map threshold moves from 0.76–0.56 to ~0.661 and can shadow most of the ground; if captures go muddy, cap the effective coverage for the cloud map or lower strength as storm rises rather than over-darkening |
| Atmosphere | `atmosphere.wesl` | add lightning pool; warm glow pools stay; optional storm dim if needed (grade remains off by default) |
| Night tint | `night_tint.wesl` | leave unchanged in storm; storm darkening should come from cloud cover/veil, not by increasing night alpha on top (would crush detail). At deep night a slight neutral lift (≤+0.08) may be needed if the scene goes too dark (ecology brief §4.2) |
| Air veil + flash | new lift pass (5.3) | Multiply factor: `mix(1, storm_veil_colour, storm*veil_alpha)` (e.g. `#7F8FAF` at 0.08–0.12) times flash factor `1 + flash * (0.10, 0.14, 0.24)`; active only in rain/storm/lightning |
| Foliage | `FoliageUniforms` | wind as above; optional wetness/snow cap later; no foliage damage |
| Fireflies | `sync_fireflies` | optional weather gate (rain/snow reduce occupancy) per ecology brief — separate lane, not needed for rendering pass P0 |

- Changing `SkyState.cloud_coverage` directly from `WeatherState` keeps the existing consumers
  (`sync_sky_pass`, `water_world`, shader_lab’s `SkyPassPlugin`) coherent without changing their
  structs. Do not also drive cloud shadow a second time through a new overlay (double darkening).
- The smoke-test `sky_pass` uses a 20 Hz redraw and only redraws when `cur` changes by thresholds
  (0.02 coverage, 0.05 wind); a smooth 6 s ramp will naturally get 20 Hz updates. When weather is
  steady, no extra redraws occur — but note the sky still animates clouds via `cloud_time`, so it
  already redraws continuously while clouds drift. That 20 Hz cost is pre-existing; weather doesn’t
  add sky cameras.
- `shader_lab`/fixed scenes register the same `FoliageMaterial`/`AtmosphereUniforms`; any new
  fields must default to zero/identity so they compile and behave as before. Weather materials
  themselves can be registered only by the smooth-terrain plugin (or registered idempotently in
  both if the lab later wants weather).

---

## 8. Bevy 0.20 / WESL implementation details

### 8.1 Material2d overlay pattern (copy the existing one)

```rust
use bevy::{
    asset::{AssetPath, embedded_asset, embedded_path},
    prelude::*,
    render::render_resource::{
        AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, ShaderType,
    },
    shader::ShaderRef,
    sprite_render::{AlphaMode2d, Material2d, Material2dKey, Material2dPipeline, Material2dPlugin, MeshMaterial2d},
};

#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct WeatherAirUniforms { /* Vec4 fields only */ }

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct WeatherAirMaterial {
    #[uniform(0)] pub uniforms: WeatherAirUniforms,
}

impl Material2d for WeatherAirMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/weather_air.wesl"))
                .with_source("embedded"),
        )
    }
    fn alpha_mode(&self) -> AlphaMode2d { AlphaMode2d::Blend }
}

// Multiply material adds the same specialize() override as CloudShadowMaterial:
fn specialize(_p: &Material2dPipeline, d: &mut RenderPipelineDescriptor, _l: &MeshVertexBufferLayoutRef, _k: Material2dKey<Self>)
    -> Result<(), SpecializedMeshPipelineError> {
    if let Some(fragment) = &mut d.fragment {
        for target in fragment.targets.iter_mut().flatten() {
            target.blend = Some(BlendState {
                color: BlendComponent { src_factor: BlendFactor::Dst, dst_factor: BlendFactor::Zero, operation: BlendOperation::Add },
                alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
            });
        }
    }
    Ok(())
}
```

- Spawn quads with the shared `FxQuadMesh` (`Mesh2d(quad.0.clone())`, `MeshMaterial2d(mat)`,
  `Transform::from_xyz(cam_x, cam_y, Z)` and scale `(vis_w, vis_h, 1)`); update transforms in the
  weather sync system from `view_metrics` + camera `Transform` exactly like `sync_atmosphere_fx`.
- All weather syncing should run after `SmoothSet::Sync` (or a dedicated `WeatherSet` after it)
  and, for ground/fog, after `ReliefViewSet::composite_relief_view` so `view_tex` is current. The
  plugin can be added to `SmoothTerrainPlugin` next to `TerrainShaderPlugin` and `TerrainSkyPlugin`.
- `Material2dPlugin` registration must be guarded with `is_plugin_added::<...>()`; shader embedding
  via `embedded_asset!` + marker resource (see `register_embedded_shaders`, `register_sky_shaders`).
- If the material binds `TerrainRelief.view_tex()`, check the handle each frame / on
  `view_dims()` change and replace it (images are removed/recreated on zoom/aspect change); also
  update the `relief_rect` uniform every frame. Keep a cached `last_*` copy of uniforms to skip
  `Assets::get_mut` when nothing changed (pattern in `sync_prop_shaders`, `prop.last_foliage != foliage`).
- No new `RenderLayers`, cameras, `RenderTarget`s, or `SpriteMaterial`s are needed for the overlays.
  `Msaa::Off` and `Hdr` are already set on the main camera; the Multiply exposure-lift relies on the
  HDR target not clamping factors above 1.

### 8.2 WESL / WGSL pitfalls

- Use the existing WESL patterns: imports at top with semicolons; `constants::MATERIAL_BIND_GROUP`;
  `@if(...)`; no `#define/#import/#ifdef`; `.wesl` extension. Plain WGSL loads but please keep WESL.
- Sampling in branches: prefer `textureSampleLevel(tex, samp, uv, 0.0)` or `textureLoad`; existing
  shaders do this everywhere to avoid uniformity errors and mip cost. Relief view is `Rgba8Unorm`
  nearest, so `textureLoad` with integer texels is exact and fastest.
- Don’t use `discard` for transparent pixels in weather overlays; return `vec4(0)` (alpha blend)
  or `vec3(1)` (multiply identity) and hide the quad when weather is off. Discard defeats early
  depth and can cost more on tiled integrated GPUs.
- Avoid dynamic loops / variable-length arrays; unroll the three rain/snow layers or call a helper
  three times. Keep shaders small; WESL→naga→wgpu compilation happens at runtime when a pipeline is
  first used. A bloated shader can add hundreds of ms (or worse) to the first weather frame.
- Colour space: the HDR main camera works in linear; existing shaders have `srgb_rgb` helpers to
  convert palette tokens to linear. Use linear tokens from the art brief; never write raw sRGB
  numbers as if linear.
- Blend identity: Multiply passes must return `vec3(1)` for “no change”; additive/alpha passes must
  return `vec4(0)` (or alpha 0). Test a zero-intensity frame against weather-off baseline.

### 8.3 First-frame compile and pre-warm

`Material2d` pipelines are prepared when a material/mesh is first rendered. `sync_*` systems can
spawn materials at startup, but if the quads are `Visibility::Hidden` while clear, the pipelines
compile the first time rain starts — a visible hitch. Options:
- Keep the quads **visible at boot with zero-intensity uniforms** for a short warm-up (or until
  the first `TERRAIN_SHOT` frame), then hide; zero-intensity shaders return identity/transparent.
- Or keep them visible at zero intensity permanently and gate only uniform updates; a few
  transparent full-view draws add negligible GPU work, but skipping them when idle is cleaner.
- Measure first-rain frame time in `perf_probe` if possible (trigger weather at a known frame).
- WESL is compiled at runtime; errors surface in Bevy logs with shader path/line. Run one capture
  per new shader early; do not pile up five untested shaders before the first launch.

### 8.4 Time, precision and wrap

- Never use Bevy’s `Globals.time` (wraps at 3600 s, per `globals.wesl`); the repo doesn’t import it.
- Use `Time<Real>` / `Res<Time>` f64 on the CPU for state, lightning timers and weather clock.
  Pass wrapped f32 clocks:
  - `weather_clock = (elapsed_f64 % 3600.0) as f32` for air/water; every periodic term must close
    at 3600 s. For our cell model, choose each layer’s `period` with `3600 / period` an integer
    (0.12 s, 0.15 s, 0.5 s, 0.4 s, 0.48 s, 1.0 s, 1.2 s all qualify) and avoid `t * speed / cell`
    with arbitrary speeds; if you need a different look, tune the period and wrap `t` per layer
    instead of overflowing one shared clock.
  - `wind_gust_clock` (if used for the gust sine/noise): wrap at a period where the chosen gust
    field closes (or pass `(sin, cos)`/precomputed 2D gust from Rust f64). Existing haze/wave
    formulas with arbitrary speeds don’t close at 3600 s; do not feed raw elapsed f32 into them
    for hours without a plan.
  - `ripple_clock` / `splash_clock` can be the same weather clock quantized: `floor(weather_clock * 8.0) / 8.0`,
    provided stage periods divide 8 Hz (e.g. 1.2 s at 8 fps ≈ 9.6 frames; choose periods that are
    integer multiples of 0.125 s: 1.25 s, 1.0 s, 0.75 s, 0.5 s → 3600/1.25 = 2880 integer, etc.).
    If period isn’t an integer multiple of the tick, the held stages wobble across the wrap.
- **Do not derive ring/splash age from rain intensity** (Pixel Paw bug: rings raced as rain
  ramped). Each cell keeps a steady beat; rain only gates which beats fire. The visual pulse
  should come from weather state smoothing, not from changing per-drop period.
- Existing `SkyState.cloud_time` and foliage `time.elapsed_secs()` remain unwrapped f32; weather
  writes to them must not make precision worse. If weather triggers a high-frequency gust field
  shared with foliage, define the gust field in a helper and pass a wrapped gust distance; do not
  accumulate `t*speed` with ever-growing f32 inside new shaders.

### 8.5 Compile checks, PNG captures and probe commands

Available in this checkout (verified):
- `cargo check` compiles Rust only; **it does not compile WESL**. README: “WESL is not compiled
  headlessly, so the first `--bin terrain` run is the GPU-pipeline check.”
- No `naga`, `wesl`, or `wgsl-analyzer` CLI on PATH; `Cargo.lock` has `naga 30.0.2` and
  `wesl 0.6.0` transitively but the root manifest has no dev-dependencies/tools. Earlier README
  notes mention manual WESL→WGSL + naga validation for some shaders, but that flow is not checked
  in. Optional follow-up for the implementation lane: add a tiny offline validator (bin/xtask
  depending on `wesl`+`naga`) or install `wgsl-analyzer` for editor checks. Until then, the only
  authoritative compile check is launching the game.

- **`--bin terrain` with `TERRAIN_SHOT`** (env-gated screenshot/diagnostic harness,
  `runtime.rs:2887-3053`):
  - `TERRAIN_SHOT=<path>` + `TERRAIN_SHOT_FRAMES` (default 90) + `TERRAIN_SHOT_TIME` (pins
    time-of-day and auto-cycle) + `TERRAIN_SHOT_CLOUDTIME` (pins cloud clock so A/B match)
    + `TERRAIN_SHOT_POS="x,y"` (start position) + `TERRAIN_SHOT_BIOME=N` (press B N times)
    + `TERRAIN_SHOT_KEY=KeyJ,KeyF` (keys pressed once) + `TERRAIN_SHOT_ALT=...` (A/B second capture
    at frame+12) + `TERRAIN_SHOT_DUMPS=prefix` (dumps every offscreen `RenderTarget` image at
    frame−20, e.g. sky_tex, cloud-shadow map, relief mask, shadow mask) + `TERRAIN_SHOT_FULLSCREEN=0`.
  - The harness exits after capture (`done && f >= want + 20`).
  - It imports only a fixed key switch; **add weather keys there** and add deterministic env
    pinning for weather (e.g. `TERRAIN_SHOT_WEATHER=storm|rain|snow|fog|...` and
    `TERRAIN_SHOT_WEATHER_TIME=18.0`) so wetness/snow/cloud states are identical across A/B runs.
    This mirrors the existing `TERRAIN_SHOT_CLOUDTIME` pattern and is essential for visual diffs.
  - Example (after keys/envs exist):
    ```
    TERRAIN_SHOT=target/weather_checks/rain_noon.png TERRAIN_SHOT_FRAMES=120 \
    TERRAIN_SHOT_TIME=0.5 TERRAIN_SHOT_CLOUDTIME=0 TERRAIN_SHOT_WEATHER=rain \
    TERRAIN_SHOT_WEATHER_TIME=22.0 TERRAIN_SHOT_KEY=KeyR \
    cargo run --release --bin terrain
    ```
    Weather keys also need to be in `dev_screenshot`’s key match (currently Q/E/J/F/G/L/K/O/U/I/Z/T
    only) — and ideally in `smooth_hotkeys` for interactive use. Shader compile errors appear in
    stderr/logs before any PNG; treat a missing PNG or error log as compile failure.
  - For biome framing use `TERRAIN_SHOT_POS` (seed-7 desert arch example in README uses
    `TERRAIN_SHOT_POS="1458.5,3185"`), `TERRAIN_SHOT_BIOME` for cycling; remember weather should
    never snow in desert/savanna (gating in `WeatherState`).

- **`perf_probe`** (`src/bin/perf_probe.rs`, boots the real `SmoothTerrainPlugin`):
  - Env: `PROBE_FRAMES` (default 300), `PROBE_WARMUP` (120), `PROBE_VSYNC=0|1`,
    `PROBE_FULLSCREEN=0|1`, `PROBE_OUT`, `PROBE_SERIES`, `PROBE_TAG`, `PROBE_EMPTY`,
    `PROBE_HIDE=sprite|mesh|all`, and FX toggles `PROBE_FX`, `PROBE_SWAY`, `PROBE_SHADOW`,
    `PROBE_BLOOM`, `PROBE_CLOUD`, `PROBE_FIREFLIES`, `PROBE_POINT_LIGHTS`, `PROBE_RIM`,
    `PROBE_RAYS`, `PROBE_GRADE`, `PROBE_RELIEF`.
  - Prints `PERF tag=... mean_ms p50_ms p90_ms p95_ms p99_ms max_ms fps_mean fps_1pct cpu_ms_per_frame entities props shadow_emitters`,
    plus `DIAG render/.../elapsed_gpu` from `RenderDiagnosticsPlugin`. Custom Material2d quads render
    in the main pass, so their cost does not get its own DIAG entry; compare frame-time deltas with
    weather off/on and per-pass toggles.
  - Add `PROBE_WEATHER=0|1|rain|storm|snow|fog` (and optionally `PROBE_WEATHER_PIN` to freeze
    accumulation) before startup; without it the probe cannot measure weather. Use
    `PROBE_VSYNC=0` for GPU headroom, `PROBE_WARMUP` long enough to include the first weather
    pipeline compile separately if desired, and run both windowed 960×540 and fullscreen because
    these overlays rasterize at output resolution.
  - Prior `/tmp/perf_probe.txt` in this environment showed a stalled run (mean 142 ms, p90 995 ms,
    cpu 23 ms/frame) and should not be used as a baseline; always run a fresh paired baseline.

- **`shader_lab`** (`src/bin/shader_lab.rs`): fixed Pond water scenes + `SkyPassPlugin` +
  `WaterPlugin` + `ShaderLabPlugin`; uses the shared `FoliageMaterial`/`AtmosphereUniforms` and
  `water_pixel.wesl` (not `world_water.wesl`). Useful for prototyping water-shader rain rings or
  fog on a static scene, but it has no relief view/world streaming and won’t exercise the smooth-
  terrain weather passes. Keep any shared struct changes zero-default so `shader_lab` still builds.
- **`terrain_preview`** (`src/bin/terrain_preview.rs`): pure CPU tile composer using `image`, no
  Bevy renderer, no WESL compile. Good for checking snow/ground palettes or static terrain
  changes, useless for verifying weather shaders.
- **Headless tests** (follow `sky.rs::tests::terrain_sky_scene_spawns_and_follows_the_shared_clock_headless`):
  `MinimalPlugins + AssetPlugin + InputPlugin`, `TimeUpdateStrategy::ManualDuration`, add
  `SmoothTerrainPlugin`, update a few frames, and assert quads/materials/uniforms/state. These do
  not compile WESL, but they catch ECS/uniform/resize/gating regressions cheaply in
  `cargo test --lib --release`.

---

## 9. Performance analysis and verification plan

### 9.1 Cost model

- All weather overlays cover the visible view at **output resolution**, even though the virtual
  grid is 480×270: at 960×540 each overlay rasterizes 518k fragments; at 1920×1080 fullscreen
  2.07M. The virtual-grid discipline saves fill-rate only for offscreen passes that render to
  480×270 targets; our overlays do **not** need offscreen targets (fragment count scales with
  window size, math is simple). In a storm at 1080p, steady weather draws:
  wet multiply + cover + fog + air + lift = 5 × 2.07M = ~10.4M blended fragments/frame; at 60 fps
  that is ~620M fragments/s, well within desktop integrated GPUs if shaders are lean, but it is
  not zero. Measure fullscreen; consider disabling the wet multiply pass (merge into cover) or
  skipping fog on low settings if p99 slips.
- **Zero offscreen targets/cameras added**: relief/sky/cloud/shadow/reflection cameras and bloom
  passes are unchanged. Adding another offscreen camera would cost more than all overlays.
- **No per-drop entities, no textures in the air pass**: CPU cost is O(1) state, 4–6 quads, and
  uniform uploads. Air-pass fragments execute 3 cell tests (hash + vector ops); ground/fog fetch
  relief once and evaluate 2–3 noise octaves. Texture fetches and branches are the costs to watch
  on integrated GPUs; avoid 5-tap relief sampling, FBM in the air pass, and per-pixel loops over
  3×3 neighbour cells.
- **State gating**: hidden quads + skipped material updates when weather intensity is zero; no
  cost in clear weather except a small logic system. This mirrors the weather-effects doc’s
  “scenes without it pay nothing” and Pixel Paw’s “write only on change”.
- **Startup/compile cost**: WESL JIT of 3–4 small shaders at boot; pre-warm. Compare startup time
  before/after; keep storm/lightning shader code out of `sky_pass.wesl`/`water_pixel.wesl` to avoid
  recompiling big megashaders. If lightning/fog are optional at boot, compile them lazily only when
  weather first activates and pre-warm at a safe moment (loading screen/menu).
- **Measured reference points from other pipelines**: weather-effects.md budgets a whole 3D storm
  on a phone/integrated profile at ~2.5 ms/frame at 720p (RTX 5080 ~1.1 ms) including wind,
  grass, tree sway, rain, wetness, lightning shadow maps; Pixel Paw’s 2D rain got 105 ms → <25 ms
  spikes by not rebuilding the baked puddle map during weather. These are not direct predictions
  for our 480×270 2D pipeline, only evidence that the overlay approach’s order of magnitude is
  small and that per-frame re-bakes/allocations are the real traps.
- **Avoid**: `water_pixel.wesl` grows; per-frame tile re-bakes; per-frame relief texture re-upload
  (already happens on camera move, pre-existing); reading the screen color every frame; dynamic
  uniform arrays sized by weather; spawning/despawning splash entities; forcing `sky_cam` redraws
  at 60 Hz; updating all prop materials every frame regardless of visibility (existing code
  already limits to view + margin and skips unchanged uniforms).

### 9.2 Verification matrix

| Check | How | Pass condition |
|---|---|---|
| Shader compile / pipeline | Fresh `--bin terrain` launch with weather keys; inspect logs; `TERRAIN_SHOT` PNG written | No WESL/naga/pipeline error; first PNG shows weather at expected time/biome |
| Ground/sprites/UI separation | A/B captures with `TERRAIN_SHOT_ALT` toggling weather; inspect HUD, outlines, explorer, props | UI identical; sprites/outlines not tinted by ground passes; contact shadows still visible on wet/snow |
| Wetness/puddles/snow accumulation | screenshots over `TERRAIN_SHOT_WEATHER_TIME` (0 / 15 / 40 / 90 s) and after rain stops | wetness dithers in stages; puddles start after ~60 % wetness; snow covers 4 stages; drying/melting slower |
| Lightning safety/cadence | unit tests on state (gaps, strokes, modes) + capture flash frames; measure mean luminance delta over full frame | ≤1 global pulse/cluster, ≥2.5 s gap, Gentle = no full-screen lift, no red; full-frame luminance delta < ~10 % |
| Zoom/anchor | captures at 0.5×, 1×, 1.5×, 2× with camera panned | streak density/size stable; lanes move with world; ground/fog registers to terrain and scales; no dither crawl |
| Dither anchoring | pan camera 1 px and compare dither phase; inspect 2×/3× | Bayer pattern locked to world px (`wpx`), no screen-fixed crawl |
| Day/dusk/night | capture rain/fog/snow/storm at 0.3 / 0.5 / 0.75 / 0.9 | weather self-grades above night tint; fog below night tint; no HDR blob except bolt/pool; warm pools stay warm |
| Performance | paired `perf_probe` runs (weather off vs each state; 960×540 and fullscreen; vsync off) | p95/p99 delta small and predictable; no new hitch on first activation; p99 stays within budget |
| Headless invariants | weather unit tests + headless `SmoothTerrainPlugin` test | state ramps/wrap/gating, quads/materials spawn once, uniforms update only on change, no SkyState literal breakage |
| Clear-weather regression | weather off capture vs current baseline (same seed/time/cloudtime/pos) | pixel-identical world and HUD; no always-on extra cost beyond hidden quads/state |

### 9.3 Suggested build order (maps to art brief P0–P3)

1. **M0 — state, clocks, plugin skeleton, debug hooks** (`WeatherState`, `WeatherPlugin`,
   `WeatherClock`, env/keys, probe hooks, empty/hidden materials, unit tests). No visual change.
2. **M1 — P0 rain story**: ground wet Multiply + cover pass (wet dither, splashes), air pass rain
   3 layers, water-shader rings + glint dulling, storm cloud coverage/wind + cloud overlay tint,
   lift pass for overcast veil. This is the first real visual/perf checkpoint.
3. **M2 — P1 storm/fog/lightning**: puddles + snow cover + snow flakes; fog pass (4.9) with valley
   mask; lightning state machine + bolt/sheet + pool + lift pulse + accessibility modes.
4. **M3 — P2 snow accumulation polish, wind coupling**: update all three wind shader copies,
   snow-over-snow rim, puddle/snow accumulation rates, optional props wet/snow caps, snowflake
   sway/gust matching foliage.
5. **M4 — polish/perf**: quality tiers (drop fog or wet pass, 2 layers), fullscreen perf runs,
   capture matrix, visual QA against art brief §8, and decide whether true curve-lift post-process
   is worth it.

---

## 10. Sources

### 10.1 Local repository (read-only)

- `docs/art-direction.md` — crisp pixel-art contract, no global grades/filters rule, palette and
  outline rules.
- `docs/research/weather-art-direction.md` — companion craft brief: tokens, cadence, layer table,
  lightning safety, and shader recipe this report builds on; §4.2/4.3/4.4/4.5 token values.
- `docs/research/weather-biomes-ecology.md` — companion weather model, biome profiles, ecology,
  accessibility defaults and M0–M4 slices.
- `src/smooth_terrain/runtime.rs` — view/zoom constants, camera setup, `dev_screenshot`, harness envs,
  `SmoothSet` ordering, `SkyState` literals in tests.
- `src/smooth_terrain/sky.rs`, `src/sky_pass.rs`, `src/sky_pass.wesl`, `src/night_tint.wesl` — sky,
  cloud maps, 20 Hz throttle, z constants, uniforms, night tint.
- `src/smooth_terrain/shader_fx.rs`, `src/smooth_terrain/shaders/{atmosphere,cloud_shadow,foliage_sway,sprite_shadow,sprite_reflection,terrain_relief}.wesl`
  — overlay pattern, uniform packing, wind copies, free slots, dither/light-pool conventions.
- `src/smooth_terrain/relief.rs`, `src/smooth_terrain/shaders/player_occlusion.wesl`,
  `crates/terrain_smooth/src/paint.rs` (2068-2155), `biome.rs` (640-658) — relief view layout,
  view-rect mapping, tests, snow ramp.
- `src/smooth_terrain/water_world.rs`, `src/smooth_terrain/shaders/world_water.wesl` — water z and
  uniforms, `world_origin`/`wpx`, sparkle threshold/ambient swell, reflection sampling of sky.
- `src/bin/perf_probe.rs`, `src/bin/shader_lab.rs`, `src/bin/terrain_preview.rs`, `Cargo.toml`,
  `README.md` (Shader FX/verification notes, WESL headless limitation, `water_pixel.wesl` JIT note).
- Bevy 0.20.1 crate sources in `~/.cargo/registry/src/...` — `mesh2d/vertex_output.wesl`,
  `mesh2d/material.rs`, `bevy_render/src/globals.wesl` (1 h wrap), `bevy_time/src/time.rs`
  (`elapsed_secs_f64`), `bevy_shader` WESL cache.

### 10.2 External sources

Fetched directly (content examined):
- [Bevy 0.20 release notes](https://bevy.org/news/bevy-0-20/) — WESL adoption, `SpriteMaterial`/2D
  extended materials, weak ordering; WESL playground/wgsl-analyzer pointers.
- [Bevy 0.19 → 0.20 migration guide](https://bevy.org/learn/migration-guides/0-19-to-0-20/) — WESL
  syntax changes, sprite material renames, scheduling changes.
- [Bevy Sprite Material example](https://bevy.org/examples/shaders/sprite-material/) — 0.20
  `MaterialExtension2d`, bindings start at 20, 16-byte uniform padding.
- [Gridwright — Seamless Weather in 2D Games](https://gridwright.store/blog/seamless-weather-2d-games-rain-snow-fog)
  — 2D weather layers, offset/speed/phase to hide repeats, rain slant along wind, screen-space vs
  world-space (`ignore_camera_scroll` / `scroll_scale`), fog speed, pixel-perfect scaling, wet
  transition order, particle caveats.
- [Pixel Dreamer — 2D fog that stays in the world](https://www.pixeldreamerstudio.com/learn/2d-fog-shader-in-godot-4-fog-stuck-to-the-screen-when-the-camera-moves-or-runs-out-at-the-edge-of-the-level-sample-the-world-position/)
  — measured world-origin vs UV fog, two noise layers, wind drift.
- [Pixel Dreamer — Scroll a shader texture for hours without the once-an-hour jump](https://www.pixeldreamerstudio.com/learn/scrolling-shader-texture-jumps-every-hour-time-rollover-3600/)
  — wrapping clocks at whole loops (same principle as Bevy’s 1 h `Globals.time`).
- [Moonjump — Rain and Puddle Reflections: GLSL breakdown](https://moonjump.com/forum/shaders-glsl/rain-and-puddle-reflections-a-complete-glsl-shader-breakdown-d1259e)
  — cell-based rain layers (`fract` falls, cell density, 3 parallax layers), puddle noise mask,
  concentric ring formula, splash loop; caveat puddle reflection needs real-scene access.
- [Phaser 4 — Stormy Lightning Clouds](https://phaser.io/oss/examples/v4.3.0/game%20objects/shader/view/stormy-lightning-clouds)
  — full shader: jagged bolt centre function, fork masks, cloud glow, flash/flicker timing and
  next-strike interval; useful as a look/timing reference, not a safety spec.
- [gokayfem/shader-skills — weather-effects.md](https://github.com/gokayfem/shader-skills/blob/main/worlds/landscape-engine/docs/weather-effects.md)
  — detailed 3D weather design notes: one wind, advected gusts, cover map, no particle simulation
  for rain, streak length = exposure, rings/wetness/puddles, heavy rain dulls water, lightning
  stroke/return-stroke references, measured budget table and gating principle.
- [CK42BB — procedural-weather-threejs weather-shaders.md](https://github.com/CK42BB/procedural-weather-threejs/blob/main/weather-shaders.md)
  — height-attenuated ground fog, rain/snow vertex wrap and wind, intensity gating; confirms fog
  as height fade (`1 - smoothstep(0, maxHeight, y)` squared) rather than screen UV.
- [Pixel Paw — Pixel Art Rain That Soaks In](https://pixelpawproductions.com/devlog/pixel-art-rain-snow-weather/)
  — staged wetness (60 % for puddles), ground-shader splashes hashed at rain density, 1-px rings
  3/5/7/9 px held two ticks, steady ring beat independent of rain amount, cover map, reflections
  exclude rain, write only on change, wetness/puddle timings; also the honest “we removed fog
  because it read as blobs” failure report.
- [Pixel Paw — Simulating Wind for Rain, Snow and Trees](https://pixelpawproductions.com/devlog/pixel-art-wind-simulation/)
  — one `wind_at`, gust bands advected by accumulated distance, f32 shader vs f64 script wrap same
  point, snow turbulence, wind-driven water/sky coupling.
- [Pixor — How to make pixel art snow](https://pixor.art/learn/pixel-art-snow) — 1–2 px flakes,
  12 frames at ~12 fps, two speeds, sideways drift, “not too many”, blue shadows, snow-over-snow
  rim, caps on up-facing surfaces, 2–4 px rain streaks.
- [Godot Shaders — Isometric Weather Shaders for Godot 4](https://godot-shaders.itch.io/isometric-weather-shaders)
  — commercial reference (AI-assisted per its disclosure): ground layer under characters + air
  layer over them, weather anchored to world, puddles/snow build up and clear, sprite surface
  material, pixel-art mode (`pixel_size`, `anim_fps`, `color_steps`), lightning hits a ground
  point, fog height slices/veil, option lists (useful as a feature checklist).
- [Imperant — Snow 2D for Godot 4](https://imperant.itch.io/snow-2d-godot) — snow finds tops of
  sprites/tiles from the art, three-depth falling snow, shelter/melt features (feature precedent).
- [The Knights of U — Fast screen-space snow accumulation shader](https://theknightsofu.com/make-it-snow-fast-screen-space-snow-shader/)
  — snow on up-facing normals + world-XZ texture sampling (2D analogue: up-facing relief mask +
  world-px noise).
- [Microsoft Learn — Xbox Accessibility Guideline 118: Photosensitivity](https://learn.microsoft.com/en-us/xbox/accessibility/xbox-accessibility-guidelines/118)
  — flash definition (10 % luminance, darker < 0.8), failure (~3/s, ~20 % screen), red-flash rule.
- [W3C — Understanding SC 2.3.1 Three Flashes or Below Threshold](https://w3c.github.io/wcag21/understanding/three-flashes-or-below-threshold)
  — ≤3 flashes/s, 25 % of 10° visual field thresholds, relative-luminance and red-flash definitions.
- [Game Accessibility Guidelines — Avoid flickering images and repetitive patterns](https://gameaccessibilityguidelines.com/avoid-flickering-images-and-repetitive-patterns/)
  — >3 flashes/s covering 25 %+ screen, sequences >5 s, “epilepsy safe” wording warning, test tool.
- [MDN — Web accessibility for seizures and physical reactions](https://developer.mozilla.org/en-US/docs/Web/Accessibility/Guides/Seizure_disorders)
  — 5–30 Hz most provocative, some sensitive below 3 Hz, 25 % area / 10 % luminance consensus,
  red sensitivity, parallax caution.
- [par-term `rain.glsl` (BigWings “Heartfelt” derivative)](https://github.com/paulrobello/par-term/blob/main/shaders/rain.glsl)
  — lens-style drop cells, hidden reset fade; cited only for the drop-fade-on-reset technique.

Search-metadata / snippet-only (page blocked or 403; not independently verified beyond snippet):
- [Godot Shaders — Simple rain/snow shader](https://godotshaders.com/shader/simple-rain-snow-shader);
  [Rain Drop (floor effect)](https://godotshaders.com/shader/rain-drop-floor-effect);
  [Rain puddles with ripples and reflections](https://godotshaders.com/shader/rain-puddles-with-ripples-and-reflection);
  [Pixel Drifting Fog (2D)](https://godotshaders.com/shader/pixel-drifting-fog-2d);
  [2D Wind Sway for Grass & Foliage](https://godotshaders.com/shader/2d-wind-sway-for-grass-foliage)
  — 2D shader precedents for cell rain, ground-fixed ripples behind the player, two-layer Bayer
  fog, world-position sway phases.
- [Naughty Dog SIGGRAPH 2016 — The Technical Art of Uncharted 4](https://advances.realtimerendering.com/other/2016/naughty_dog/NaughtyDog_TechArt_Final.pdf)
  (and [history.siggraph.org copy](https://history.siggraph.org/wp-content/uploads/2022/09/2016-Talks-Brinck_The-Technical-Art-of-Uncharted-4.pdf))
  — unified wetness function, artist “Wetness” and “Porosity” parameters; source of the
  porous-vs-smooth wetness framing.
- [Sébastien Lagarde — Water drop 1: Observe rainy world](https://seblagarde.wordpress.com/2012/12/10/observe-rainy-world/)
  (and parts 2b–4a) — canonical wet-surface/puddle/ripple series; cited as background for
  wetness phases and puddle fill.
- [Unity Shader Graph — Weather samples](https://docs.unity3d.com/Packages/com.unity.shadergraph@17.5/manual/Shader-Graph-Sample-Production-Ready-Weather.html)
  — rain subgraphs; applying every rain effect at once is expensive, choose only what is needed.
- [FLightningStrike API docs](https://mowoengine.com/docs/api/game/flightningstrike) — ground
  flashes usually 3–4 return strokes 40–100 ms apart.
- [Squall — weather FX pack](https://pangamanstudios.itch.io/squall-weather-fx) — 2–4 depth
  layers, far drops dimmer/slower/smaller, 8-frame lightning strike/flicker/re-strike/fade.
- [YouTube — Pixel Art Rain Shader](https://www.youtube.com/watch?v=ony4o3E0J20) — t3ssel8r’s
  layering taxonomy (streaks, sloped-ground splashes, top-edge spatter, puddle ripples).
- [Reddit — Zero Particles! Rain Shader + Water Ripples (3D Pixel Art)](https://www.reddit.com/r/godot/comments/1j6xlvj/zero_particles_rain_shader_water_ripples_3d_pixel/)
  — SDF rain in world space driven by camera position.
- [Stardew Valley decompiled `Game1.cs`](https://github.com/Dannode36/StardewValleyDecompiled/blob/main/Stardew%20Valley/StardewValley/Game1.cs#L13949-L13956)
  — camera-compensated rain/snow loops (as cited in the art brief).
