# 04b — WaterCore: lifted Rust simulation core (GDExtension) — API & build notes

Status: **built, tested and loaded on Godot 4.8** (`/usr/bin/godot` 4.8.stable) via a fresh
temp project smoke test. Crate `godot_core` lives in `godot/rust_core/`; GDExtension manifest
is `godot/core.gdextension`; built library is `godot/bin/libgodot_core.so` (debug).
Original Bevy repo files were not modified.

## 1. Crate layout

```
godot/rust_core/
  Cargo.toml            # crate godot_core, crate-type ["cdylib","rlib"], own [workspace]
  build.sh              # build + copy .so into godot/bin/ (debug|release)
  assets/props/
    Rocks.png           # copies of the Pixel Crawler sheets embedded via include_bytes!
    Vegetation.png
  src/lib.rs            # GDExtension entry: WaterCore (RefCounted) + GodotCoreExtension
  src/water/mod.rs      # lifted WaterSim + helpers + WaterConfig + tick glue (~10.2K lines)
  src/water/tests.rs    # 27 ported Bevy tests + 2 added tests + golden parity test
  target/               # cargo target dir (~1.7 GB debug; should be gitignored, not part of repo)
godot/core.gdextension
godot/bin/libgodot_core.so
```

Dependencies: `godot = { version = "=0.5.6", features = ["api-4-7"] }`, `image = { version =
"0.25", default-features = false, features = ["png"] }` (for the two embedded PNG sheets).
No `glam`: `Vec2`/`Vec4` are tiny local structs (`water::Vec2`/`water::Vec4`) preserving the
Bevy signatures (`player_start() -> Vec2`, `sky_params_for_scene() -> Vec4`).
`[workspace]` in `rust_core/Cargo.toml` keeps it out of the original Bevy workspace (which it
sits inside on disk). Dev profile: `opt-level = 1` for the crate, `opt-level = 3` for deps.

## 2. Build & test commands

```bash
# debug build + copy to godot/bin/libgodot_core.so
godot/rust_core/build.sh            # == cargo build --manifest-path godot/rust_core/Cargo.toml; cp
# release build + copy to godot/bin/libgodot_core.release.so (best effort, same code)
godot/rust_core/build.sh release

# unit tests (sim compiled as rlib; godot extension entry links fine under cargo test)
cargo test --manifest-path godot/rust_core/Cargo.toml
```

Measured on this machine (cold, with another agent's Bevy release build competing for CPU):
debug build **16 min 10 s** (almost all of it compiling `godot-core`/`godot-ffi`; incremental
rebuild of the crate itself ~1.5–8 s). Tests: **29 passed; 0 failed** in ~3.6 s.
(The `.so` is 218 MB debug; release build not run yet — see TODO.)

## 3. How the lift was done

Sliced from `src/water.rs` by line ranges with a script (`/tmp/extract_core.py`, one-off):

| Original `src/water.rs` | What | Destination |
|---|---|---|
| 21–164 | header constants + `WaterSceneKind` (+ `toggled`, `display_name`, `window_title`, `player_start`, `shader_mode`) | `water/mod.rs` |
| 170–238 | scene landmark constants, `sky_params_for_scene` | `water/mod.rs` |
| 240–2348 | bed palettes, `TileKind` helpers, Pixel Crawler sheet decode + ramps/overlays, rock/stone composition (`PcCanvas`, `compose_water_rock`, …), `RockStamp`, first `impl WaterSim` block (`put_boulder_px`, `paint_water_boulder`, …), `paint_bed_pixel`, `bed_water_idx`, `COCONUT_COL` | `water/mod.rs` |
| 2508–2553 | `WaterConfig` (now plain struct, no `Resource`) | `water/mod.rs` |
| 2599–2612 | `TileKind` | `water/mod.rs` |
| 2614–2663 + 2684–2699 | `WaterSim` struct without `Handle<Image>` fields / `material_handle` | `water/mod.rs` |
| 2701–2973 | `default_flora_seed`, `hash2`, noise, SDFs (`lagoon_sdf`, `pond_sdf`, `swamp_sdf`, `river_sdf`, `beach_shore_y`, …), `ocean_depth_at` | `water/mod.rs` |
| 2974–3103 | constructors — rewritten without handle params (`new(view_w,view_h,sim_w,sim_h)`, `new_with_scene(scene,…)`, `new_blank(scene,…)`) | `water/mod.rs` |
| 3104–3140 | `rebuild_with_flora_seed`, `rebuild_active_scene` | verbatim |
| 3141–3207 | `switch_scene` — `Assets<Image>` param + repack block removed; opening disturbances moved to `apply_opening_state()` (identical code) | adapted |
| 3208–10198 | the rest of `impl WaterSim` (queries, flood/surf/ocean/waterfall clocks, `step_physics_substep`, procedural flora painters, all six `build_*_scene`, `pack_meta_rgba` / `pack_flow_rgba` / `pack_world_rgba` / `pack_sim_rgba`) | **verbatim** |
| 2508–2553, 10507–10694, 10696–10704 | Bevy systems `emit_ambient_and_waterfall_ripples`, `step_water_physics` → `WaterSim` methods (`dt`, `&cfg` explicit; particle-queue push dropped); `setup_water_scene` initial seeds → `apply_opening_state` | ported |
| 11040–12389 | `#[cfg(test)] mod tests` (27 tests) → `water/tests.rs` (`mod tests;` gated by `#[cfg(test)]`) | adapted as noted in §7 |

Removed (Bevy-only glue, all in `src/water.rs` 2354–2610, 2684–2708, 10204–11034):
`WaterPlugin`, `WaterUniforms`, `WaterPixelMaterial`, `SrColorMaterial`/`Material2d` impl,
`register_embedded_water_shader`, `StartupScene`, `CharReflectionUniform`, `WaterScaleState`,
`WaterParticleQueue`, `FishStartleQueue`, `SplashBurstEvent`, `RockSmashEvent`,
`make_image_nearest`/sky/cloud/shadow image makers, `setup_water_scene`, hotkeys,
integer-scaling system, pointer input system, `sync_water_shader_and_textures`.
`WORLD_KIND_GROUND/CANOPY/ROCK/LILY/PUDDLE = 0..4` were copied from `src/world_fx.rs`
(needed by the scene painters and tests).

Nothing inside the lifted `WaterSim` impl block was edited except constructors / `switch_scene`.

## 4. `WaterCore` API (GDScript, `RefCounted`)

Construct with `WaterCore.new()` / `ClassDB.instantiate("WaterCore")`. A fresh instance is
already **started on Beach (2)** with opening disturbances (`WaterSim::default()` =
`WaterSim::started(Beach)`), so getters work before any `start()`. Call `start(scene)` to
(re)build from scratch, or `tick()` directly.

Scene indices: **0 = Cenote, 1 = River, 2 = Beach, 3 = Pond, 4 = Swamp, 5 = Ocean** (enum
order of `WaterSceneKind`). Out-of-range scene ids fall back to Beach.
Coordinates: **view space** = 480×270 virtual pixels; **sim space** = 240×135 cells
(view→sim is exactly ×0.5 on both axes). `tick` should be called from `_physics_process`
at 60 Hz with `1.0/60.0` (Bevy `FixedUpdate` at 60 Hz, `SIM_SUBSTEPS = 2`).

### Lifecycle / sizes
| Method | Returns | Meaning |
|---|---|---|
| `start(scene: int)` | — | Rebuild from scratch like Bevy `setup_water_scene`: `new_with_scene` + opening disturbances. Resets `elapsed`, timers, RNG, dirty flags, `revision = 1`, `flora_seed = default_flora_seed(scene)`. |
| `scene_kind()` | int | Active scene index 0..5. |
| `switch_scene(scene: int)` | — | Bevy `switch_scene` semantics: no-op if same scene; else re-bakes, `revision += 1`, resets `prev_cursor_sim`, `flora_seed = default_flora_seed(scene)`, re-applies opening disturbances. **Keeps `elapsed`/timers.** Re-read the four startup textures afterwards (callback owns GPU upload). |
| `view_w()/view_h()` | int | 480 / 270. |
| `sim_w()/sim_h()` | int | 240 / 135. |

### Startup textures (fetch after `start()`/`switch_scene()`; upload to `Image`/`ImageTexture`)
| Method | Size | Format |
|---|---|---|
| `scene_rgba()` | 480·270·4 = 518 400 | RGBA8, **sRGB** scene art (`terrain_rgba`; Bevy `Rgba8UnormSrgb`). |
| `meta_rgba()` | 518 400 | RGBA8 linear: R solid (0/255), G depth (clamp 0..1 ×255), B reflection code (`round(view_refl_dist/96 × 230)`, 0..230; 242 = LilyPad; 255 = WetSand on solid cells; 0 on other solid cells), A shadow (0..1 ×255). |
| `flow_rgba()` | 518 400 | RGBA8 linear `flow_tex` at t=0. River/Beach: R = 0.5+vx/2, G = 0.5+vy/2, B = speed/exposure, A = obstacle foam; on Beach solid `WetSand`/`DrySand` pixels: (128,128,0, wetness×255) instead. Cenote: inside fall box (`|x−314|≤18`, y∈[17,59], pixel centres) R = waterfall flow ×255, G=B=0, A=255; else (0,0,0,0). Swamp: `view_swamp_veg` RGBA (R duckweed, G highlight bias, B algae, A 255). Pond/Ocean/Cenote outside box: (128,128,0,0). |
| `world_rgba()` | 518 400 | RGBA8 linear `world_tex`: R height_px, G gloss, B kind code (0 ground, 1 canopy, 2 rock, 3 lily, 4 puddle), A canopy density. Zeroed for Ocean; baked for Pond/Swamp/Cenote/River/Beach. |
| `sim_rgba()` | 240·135·4 = 129 600 | RGBA8 linear `sim_tex` at current state (call once at startup, then use `pack_sim()`). Solid cells: (128,128,128,0); else R = 0.5+clamp(h/3, ±0.5), G = 0.5+clamp(0.45·dh/dx, ±0.5), B = 0.5+clamp(0.45·dh/dy, ±0.5), A = foam×255. |

Byte arrays are row-major, top-left origin, no padding — directly usable with
`Image.create_from_data(w, h, false, Image.FORMAT_RGBA8, bytes)` and
`ImageTexture.update(img)` (same RGBA8 bytes as Bevy's `Image.data`).

### Per-frame
| Method | Returns | Meaning |
|---|---|---|
| `tick(dt: float)` | — | One fixed tick (call at 60 Hz, `dt = 1/60`): `emit_ambient_and_waterfall_ripples(dt, cfg)` then `step_water_physics(cfg)`. `elapsed += dt`; timers use `dt`; beach wetness + waterfall flow advance by fixed `1/60` s. |
| `pack_sim()` | PackedByteArray (129 600) | `pack_sim_rgba` of current state (every tick). |
| `pack_flow_if_dirty()` | PackedByteArray (518 400 or empty) | If `beach_wet_dirty or wf_dirty`: repacks `flow_tex` and **clears both flags**, else returns empty (keep previous texture). Matches Bevy sync. |
| `elapsed()` | float | Sim clock (sum of tick dt). |
| `set_elapsed(t: float)` | — | Override clock (freeze/seek for deterministic captures). Does not move timers or wetness. |
| `beach_wet_dirty()` / `wf_dirty()` | bool | Dirty flags (also cleared by `pack_flow_if_dirty`). |
| `flora_seed()` | int | `u64` flora seed reinterpreted as signed 64-bit (`& 0x3FF` feeds `flow_params.w`). |
| `shader_mode()` | float | 0 Cenote, 1 River, 2 Beach, 3 Pond, 4 Swamp, 5 Ocean. |
| `revision()` | int | `scene_revision`: 1 at construction/`start`, +1 per actual `switch_scene`/rebuild. |

### Queries / interaction
| Method | Returns | Units / meaning |
|---|---|---|
| `wading_depth(x, y)` | float | View px → normalized `view_depth` (0 outside water/on stone land; water cells = depth 0..1). `MAX_WADE_DEPTH = 0.36`. |
| `can_player_stand(x, y)` | bool | View px. Walkable land or water ≤ 0.36 depth; checks foot pixel + 4 px left/right; view bounds [14, view_w−15] × [40, view_h−10]. |
| `can_player_enter(x, y)` | bool | View px. Land, water, lily pads passable (swim in deep water); cliffs/rocks/trees/waterfall blocked. |
| `inject_disturbance_view(x, y, radius, strength)` | bool | View px centre; `radius` in **sim cells** (e.g. 3.8 click, 6.2 heavy), `strength` wave units (negative = splash; e.g. −2.6 click, −4.6 heavy; clamped ±6). Returns whether any non-solid cell touched. |
| `inject_wake_segment(x0, y0, x1, y1, radius, strength)` | — | Endpoints in **sim cells** (rounded ints), radius in cells (2.6), strength negative (−0.98). Exact original signature. |
| `inject_wake_segment_view(x0, y0, x1, y1, radius, strength)` | — | Convenience: endpoints in view px, converted ×0.5 and rounded to sim cells like Bevy's pointer handler. Radius/strength unchanged. |
| `set_elapsed(t)` | — | see above. |

### Shader-parameter extras (values Bevy wrote into `WaterUniforms` each frame)
| Method | Returns | Meaning |
|---|---|---|
| `sky_params()` | PackedFloat32Array[4] | `sky_params_for_scene`: (enabled, strength, wave_tilt, perspective). Beach = (1, 0.78, 0.44, 1). |
| `flow_params()` | PackedFloat32Array[4] | (shader_mode, 26.0 Beach else 32.0, 0.72 Beach else 0.85, (flora_seed & 0x3FF) as float). |
| `cenote_bounds()` | PackedFloat32Array[4] | (cx, cy, rx, ry) view px: Beach tide pool (392,142,34,17), Pond (240,152,104,48), Swamp (240,162,152,62), else Cenote (278,156,84,50). |
| `beach_boulder_count()` | int | 4. |
| `beach_boulder(i)` | PackedFloat32Array[4] | (cx, cy, rx, ry) view px of `BEACH_SURF_BOULDERS[i]`, (0,0,0,0) out of range. |
| `beach_smash_u(i)` | float | 0..1 smash phase of boulder `i` at current `elapsed` (`beach_boulder_smash_u`), same clock the sim uses — for shader spray sync. |

Still **not** exposed (Bevy material wrote them): `time_and_params`, `visual_params`,
`ambient_and_grid`, `waterfall`, `char_info`/`char_anim`, `sun_info`, `sky_mood`, `sky_wind`,
`sky_rot`. Constants are in `water/mod.rs`; sky time-of-day (`SkyState`) is a TODO (§8).

GDScript sketch:
```gdscript
var core := WaterCore.new()
core.start(2)                               # Beach
var img := Image.create_from_data(480, 270, false, Image.FORMAT_RGBA8, core.scene_rgba())
# ... meta/flow/world/sim similarly; flow_tex = ImageTexture.create_from_image(...)
func _physics_process(_d):
    core.tick(1.0 / 60.0)
    sim_texture.update(Image.create_from_data(240, 135, false, Image.FORMAT_RGBA8, core.pack_sim()))
    var f := core.pack_flow_if_dirty()
    if not f.is_empty():
        flow_texture.update(Image.create_from_data(480, 270, false, Image.FORMAT_RGBA8, f))
```

## 5. Godot smoke test (fresh temp project, verified)

```bash
rm -rf /tmp/watercore_smoke && mkdir -p /tmp/watercore_smoke/bin
cp godot/core.gdextension /tmp/watercore_smoke/
cp godot/bin/libgodot_core.so /tmp/watercore_smoke/bin/
# project.godot (config_version=5, name=WaterCoreSmoke, features 4.8, gl_compatibility) + smoke.gd
cd /tmp/watercore_smoke
/usr/bin/godot --headless --path . --import        # writes .godot/extension_list.cfg; at exit
                                                   # Godot dumps core (see below) — files are valid
/usr/bin/godot --headless --path . --script smoke.gd
```

Observed:
- `--import` prints `Initialize godot-rust (API v4.7.stable.official, runtime
  v4.8.stable.arch_linux, safeguards strict)`, scans, writes `.godot/extension_list.cfg`
  (`res://core.gdextension`) and still **crashes with SIGABRT/core dump on exit** (exit 134),
  same as the lead's PoC. Workaround: ignore the exit code after the files exist, or check
  for `.godot/extension_list.cfg` (`godot --headless --import || true`). The extension itself
  is fine.
- `--script smoke.gd` (SceneTree) → **exit 0, 49 checks ok, 0 failed**: instantiate via
  `ClassDB.instantiate("WaterCore")`; `start(2)`; view 480×270 / sim 240×135; `revision 1`,
  `elapsed 0`; `scene_rgba`/`meta_rgba`/`flow_rgba`/`world_rgba` = 518 400 bytes, `sim_rgba`
  = 129 600, `pack_sim` = 129 600; `pack_flow_if_dirty` empty before ticks; Beach start
  (216,82) dry & walkable; depth at (216,240)=0.742 > 0.36 enterable; boulder (78,182)
  blocked; 120 ticks → `elapsed` 2.0000 and sim bytes changed; flow update 518 400 after
  ticks, then clean/empty; `inject_disturbance_view(200,188,7,-2)` true;
  `inject_wake_segment`/`_view`; `sky_params` [1.0, 0.78, 0.44, 1.0]; `flow_params`
  [2.0, 26.0, 0.72, 672.0]; `cenote_bounds` [392,142,34,17]; boulder 0 [78,182,16,10.2];
  `switch_scene(0)` keeps elapsed, bumps revision to 2, `wf_dirty` true after one tick and
  `pack_flow_if_dirty` returns 518 400 then empty; `set_elapsed(12.5)`; `start(2)` resets;
  all 6 scenes start and tick.
- Smoke project files are in `/tmp/watercore_smoke/` (throwaway).

For the real `godot/` project the same applies: run `godot --headless --path godot --import`
once after `core.gdextension`/library changes (expect the exit crash; check
`godot/.godot/extension_list.cfg`), then scripts can use `WaterCore`.

## 6. Test results (`cargo test --manifest-path godot/rust_core/Cargo.toml`)

```
running 29 tests
... 29 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.59s
```

- **All 27 original `src/water.rs` tests were ported** (none dropped): disturbance_propagates_to_neighbors,
  shoreline_reflects_wave_energy, damping_decays_wave_energy_over_time,
  headless_fixed_update_steps_simulation (adapted, see §7), wake_segment_creates_continuous_disturbance,
  elliptical_3_4_wave_propagation_foreshortens_y, cenote_lagoon_walkability_and_depth_tiers,
  cenote_waterfall_plunge_gully_and_live_foam, cenote_waterfall_flow_field_is_live_and_packed,
  river_walkability_depth_and_venturi_speedup, river_potential_flow_deflects_and_foams_around_hero_boulder,
  river_pde_advects_ripple_downstream, beach_walkability_bathymetry_and_tide_pool,
  pond_scene_bathymetry_walkability_and_scene_mode, beach_wave_train_reaches_shore_and_breaks_on_rocks,
  beach_swash_soaks_sand_and_keeps_it_wet_after_backwash, beach_sets_build_a_stronger_shore_break,
  pond_world_fx_inputs_cover_heights_gloss_kinds_and_puddles, original_scenes_bake_world_fx_inputs,
  ocean_scene_is_water_only_and_has_depth_gradient, ocean_swell_rolls_upward_across_the_frame,
  swamp_scene_bathymetry_walkability_and_scene_mode, swamp_world_fx_inputs_cover_heights_gloss_kinds_and_puddles,
  swamp_surface_art_and_duckweed_map, procedural_flora_varies_by_seed_and_respects_habitat,
  pond_reflection_map_mirrors_first_land_row_including_deep_water,
  pixel_crawler_rock_library_covers_variety_and_preserves_gully.
- Adaptation notes: `Handle::default()` args dropped; `..default()` → `..Default::default()`;
  `headless_fixed_update_steps_simulation` drives the lifted `WaterSim::tick(1/60, &cfg)` 8×
  instead of a Bevy `App` (asserts elapsed > 0.10 and propagation to (37,44) — same intent).
- Added tests: `beach_startup_pack_sizes_and_determinism` (buffer sizes, determinism, and
  FNV-1a 64 fingerprints of Beach startup buffers: scene `95fca0a3d99dfa84`, meta
  `f07755c8680d7ac1`, flow `5ddd10cd3452d6ee`, world `acd8f74cfcff155d`, sim
  `dab058af7f026fd7`) and `parity_with_bevy_golden_when_available`.

### Data parity vs Bevy

`parity_with_bevy_golden_when_available` reads `godot/tests/golden/` (produced by
`godot/tools/ref_dump` from the unmodified Bevy crate) and byte-compares, for all six
scenes: `scene.rgba`, `meta.rgba`, `flow.rgba`, `world.rgba`, `sim.rgba` at t=0, plus
`flow_t60/sim_t60` and `flow_t180/sim_t180` after 180 fixed `tick(1/60)` calls from
`WaterSim::started(scene)` (new_with_scene + opening disturbances, then the fixed-tick
chain). **At the time of writing the golden files did not exist yet** — the ref_dump build
failed compiling the original `pixel_water_sim` lib (`E0599 no method named in_set` at
`src/smooth_terrain/water_world.rs:290`, likely a bevy feature/lock mismatch in that
standalone crate, see `godot/tools/ref_dump/target/build.log`), so the test printed
(message `[parity] .../tests/golden not found — skipping Bevy golden comparison`, visible
with `--nocapture`) and passed via the checksum test above. If debug-vs-release float
output ever differs, also run `cargo test --release` (goldens were dumped with a release
build of the Bevy crate); only `powi(2)` is used, which lowers to `x*x` in both profiles. Re-run `cargo test` once goldens exist; nothing else is needed. The
lifted arithmetic is a verbatim copy (same `f32` ops, same constants, no fast-math), so
byte equality is expected.

## 7. Known deviations from the Bevy code

1. **No handles/materials/rendering**: `Handle<Image>` fields, `WaterPixelMaterial`,
   `WaterUniforms`, `WaterPlugin`, `StartupScene`, `CharReflectionUniform`,
   `WaterScaleState`, particle/fish-startle queues and all Bevy systems/hotkeys/pointer
   handling are gone. GPU upload, input mapping and shader uniforms are GDScript's job.
2. **`switch_scene` no longer repacks textures** (the `Assets<Image>` block): the caller
   re-reads `scene_rgba()/meta_rgba()/flow_rgba()/world_rgba()`. Sim state is identical.
3. **`WaterParticleQueue` rock-smash events dropped** in the emit port (render-only push).
   Sim state unaffected. `beach_smash_u(i)` exposes the same smash phase for visuals.
4. **`WaterSim::new_with_scene` does not apply opening disturbances** (same as Bevy; unit
   tests rely on calm scenes). `WaterSim::started(scene)` = `new_with_scene` +
   `apply_opening_state()` = what `setup_water_scene` produced; `WaterCore::start` uses it.
   `switch_scene` calls `apply_opening_state()` (same match moved out of `switch_scene`).
5. **`WaterConfig` is a plain struct** (not a Bevy `Resource`); `WaterCore` owns one
   default-constructed copy; no runtime toggles are exposed yet (ambient, caustics,
   dither, damping, etc. are fixed at defaults).
6. `WaterSim` constructors take no handles; `Vec2`/`Vec4` are local minimal structs;
   `WORLD_KIND_*` constants copied in-module.
7. `emit_ambient_and_waterfall_ripples(dt, cfg)` / `step_water_physics(cfg)` are now
   `WaterSim` methods; `tick(dt, cfg)` chains them. Bevy's `Time<Fixed>` delta is the `dt`
   passed in (60 Hz → 1/60). Wetness/waterfall advection remain fixed 1/60 s per call.
8. `switch_scene` integer scene ids map to enum order; invalid ids fall back to Beach
   (GDScript-facing choice, not in Bevy).

## 8. TODOs / next steps

- **Golden parity**: fix `godot/tools/ref_dump` build (or dump from a temp copy of the
  crate without `smooth_terrain`), generate `godot/tests/golden/`, run
  `cargo test parity_with_bevy_golden_when_available` and record pass/fail here.
- **Sky state / remaining uniforms**: `SkyState` (sun dir/visibility, day/twilight/night
  factors, cloud coverage/wind, moon) lives in `src/sky_pass.rs` and is Bevy-typed; not
  lifted yet. `sun_info`, `sky_mood`, `sky_wind`, `sky_rot` (world-FX flag) must be provided
  to the shader by GDScript or a later core addition. `time_and_params`, `visual_params`,
  `ambient_and_grid`, `waterfall`, `char_info`/`char_anim` are plain constants + player
  data (see `WaterConfig` defaults / `WaterSceneKind::player_start`).
- **Player/critter particles**: GDScript decides splash/wake particles; core only injects
  waves. Fish startle events were dropped with the queues.
- **Release build**: `build.sh release` not run yet (expect long compile of `godot-core`
  in release). `.gdextension` currently points `linux.release.x86_64` at
  `res://bin/libgodot_core.release.so`.
- **Debug `.so` is 218 MB** (full debuginfo) and `godot/rust_core/target/` is ~1.7 GB; add
  `godot/rust_core/target/` (and optionally `godot/bin/`) to `.gitignore`, and consider
  `strip`/`debug = 0` in the dev profile if repo size matters.
- **WaterCore integration in `godot/` project**: the main project still needs
  `--import` to register the extension; `main.gd` was written by other agents and may
  currently stub the water; wire `WaterCore` there (textures + `tick` + uniforms).
- Performance of the debug build in Godot (release vs debug) not measured; sim tick is
  the same code as Bevy's `FixedUpdate`, expected ≥ 60 FPS at opt-level 3.
- `godot --headless --import` exit crash (SIGABRT after writing extension_list.cfg) is
  still present with godot-rust 0.5.6 on Godot 4.8; harmless for scripts but CI must
  tolerate/check files instead of exit code.
