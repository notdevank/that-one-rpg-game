# 08 — Scope inventory, verification, parity harness and roadmap

Status: research done by lead.

## Scope inventory of "the whole game" today

| Feature | Where | Class for the port |
|---|---|---|
| Six fixed water scenes: Cenote, River, Beach, Pond, Swamp, Ocean (each with its own palette, wave behaviour, reflections, bed art, flora, particles) | `src/water.rs` (12.4K), `src/water_pixel.wesl` (4.3K) | **Core** — port all |
| Water PDE sim (240×135, 2 substeps @ 60 Hz) | `WaterSim` in `src/water.rs` | **Core** — lift to Rust core |
| Scene painting (terrain and beds, flora, rocks, lily pads, etc.) | `WaterSim::build_*_scene` | **Core** — lift to Rust core |
| Dynamic sky + day/night cycle (sky equirect, cloud shadows, night tint) | `src/sky.rs`, `src/sky_pass.rs` + `.wesl` | **Core** — port |
| World FX overlay (shadows, AO, wet reflections, cloud shadows, haze) | `src/world_fx.rs` + `world_shader.wesl` + `world_shadow_mask.wesl` | **Core** — port |
| Player (walk/sprint/wade/swim/jump, 8-dir animation, reflection, shadow) | `src/player.rs`, `src/player_art.rs` | **Core** — port |
| Particles (splash, wake, waterfall spray/mist, ambient 8 fps, footprints, fireflies...) | `src/particles.rs` | **Core** — port (trim ambient extras for RPG direction) |
| Fish schools + critters | `src/waterflock.rs`, `src/critters.rs` | **Core-ish** — port after scenes |
| HUD + hotkeys (scene switch, toggles, scale, time) | `src/hud.rs`, `water.rs`, `sky_pass.rs`, `world_fx.rs` | **Core** — port |
| Smooth heightfield terrain world (RPG world): generation, biomes, hydrology, grass V6/G1, hero trees, props, camera, locomotion, swim, weather, fire, world water, occlusion, relief shaders | `crates/terrain_smooth`, `src/smooth_terrain/*`, 13 WESL shaders | **Core (RPG)** — port after fixed scenes; crates reusable as-is |
| Legacy cell terrain + desert sand + authoring previews | `crates/terrain_engine`, `src/terrain`, `src/bin/desert.rs`, `sand_preview`, `terrain_cells*` | **Drop** (keep in Bevy repo) |
| Shader lab experiments | `src/shader_lab` | **Drop** |
| Preview/perf/test bins (`player_sheet`, `terrain_preview`, `perf_probe`, ...) | `src/bin` (16 bins) | **Tools** — reuse as bake/export tools; do not port UI |

Test counts as executable specs: `src/water.rs` has 27 `#[test]`s; `crates/*/tests` 62 tests;
other modules have inline tests as well (~29K test lines total across the repo).

## Reference & parity tooling

- **Bevy reference frames**: the built binary `target/release/pixel_water_sim` runs on the live
  Wayland display; `grim` is installed for screenshots (niri). Preview bins (`player_sheet`,
  `terrain_preview`, `fire_preview`, `water_beds_preview`, `sand_preview`, `author_preview`)
  render PNGs without interaction to `target/...` — useful golden art references.
- Deterministic checks are easier at the **data level** first: compare Rust-core outputs (scene
  `terrain_rgba`, `meta`, `flow`, `world`, sim frames after N ticks for fixed seeds) against the
  Bevy `WaterSim` via a test binary or added debug dump. Pixel-level shader comparison comes
  after the pipeline is up.
- **Godot capture**: windowed run + `get_viewport().get_texture().get_image().save_png()` works
  here; remember the image is linear when HDR 2D is on. `--headless` does not render. For
  deterministic frames, drive elapsed time explicitly (expose time setters in the core / pass a
  fixed `delta` and a fixed sim start state instead of relying on wall-clock).
- **Image diff**: Python PIL + numpy available on this machine.
- **Godot tests**: a `SceneTree` script under `tests/` (as in the older `godot game/tests`)
  run with `godot --headless --path godot --script tests/xxx.gd` — exit code 0/1; shader compile
  checks via `load("res://shaders/x.gdshader")`; script logic checks against the Rust core.
- **Rust tests**: `cargo test --manifest-path godot/rust_core/Cargo.toml` — port the relevant
  `src/water.rs` unit tests as the core is lifted.

## Recommended roadmap (gated)

| Phase | Deliverable | Gate / DoD | Effort |
|---|---|---|---|
| P0 Research | these memos + synthesis | decisions fixed: 2D, Godot 4.8, Rust core via GDExtension, custom post chain | done |
| P1 Scaffold | `godot/` project: 480×270 viewport, integer scaling, nearest, HDR 2D, `rust_core` cdylib loads (`WaterCore` stub), headless test runner, shader compile check, post-process layer skeleton | headless test loads `WaterCore`; windowed run shows 480×270 test pattern crisp at 2×; `cargo test` green | S |
| P2 Core | lift `WaterSim` + helpers + tests into `rust_core`; `startup_textures` + `tick` + `pack_sim/flow`; scene switch; Beach scene data | Rust tests for Beach invariants ported & green; dumped Beach `terrain_rgba`/`meta`/`flow`/`world` match Bevy reference dumps | M–L |
| P3 Shaders | WESL→GDShader translator; port `water_pixel` (all scenes branches), `sky_pass`, `world_shader`, `world_shadow_mask`, `night_tint`; sky/shadow SubViewports; post-process (bloom + PBR Neutral) | every `.gdshader` compiles headless; Beach renders with live sim, sky reflections, world FX, night tint; visual parity vs Bevy noon screenshot reviewed | M–L |
| P4 Beach slice | input (mouse/keys), player atlas + controller (walk/wade/swim/jump), minimal particles, HUD, scene hotkeys (Beach), window scale keys | playable Beach: wade/swim/wake, jump splash, time scrub, FX toggle, HUD text; parity screenshot; `+`/`-` scaling | M |
| P5 Other scenes | River/Cenote/Pond/Swamp/Ocean via scene builders + shader branches (same shader), fish/critters canvases | each scene loads and runs; scene-specific features checked (waterfall, surf, tide pool, lily pads, swamp boardwalk) | M–L |
| P6 Systems | full particles (Rust core), fish/critters, weather (fixed-scene part), hotkey/toggle completeness, perf pass | parity + perf 60 fps at 3×/4×; full hotkey list works | M–L |
| P7 World | link `terrain_smooth` + `water_beds`; tile streaming, props, overlays (13 shaders), player locomotion/swim/camera, water world, weather/fire/world-life | `--bin terrain` equivalent demo runs in Godot; RPG world base | L–XL |
| P8 Ship | exports, tests, perf, docs | release build, clean checkout instructions, docs | M |

Ordering constraints: P1 before everything; P2 and the shader translation (part of P3) can run
in parallel; P3 Beach rendering needs P2 Beach data + translated water shader; player (P4)
needs P3's uniform wiring; terrain (P7) depends on the shader translator from P3 and the Rust
core patterns from P2.

## Repository layout

```
godot/
  project.godot
  scenes/main.tscn
  scripts/           # main.gd, water_canvas.gd, sky.gd, world_fx.gd, player.gd, hud.gd, ...
  shaders/           # water_pixel.gdshader, sky_pass.gdshader, world_shader.gdshader, ...
  rust_core/         # Cargo crate: GDExtension + core tests (water sim, later terrain)
  core.gdextension
  tools/             # wesl_to_gdshader.py, bake scripts
  tests/             # headless Godot tests + parity/diff scripts
  docs/research/     # these memos
```

The original Bevy repo stays untouched as the reference; no changes outside `godot/`.
