# 04 — Runtime architecture: Rust core via GDExtension (verified) vs GDScript

Status: research done by lead, with a working PoC built and loaded on this machine.

## Verdict: keep the heavy simulation and procedural-art core in Rust, exposed through GDExtension

Evidence:
- `godot` (godot-rust / gdext) **0.5.6** is on crates.io and supports Godot 4.8: its features
  include `api-4-2` … `api-4-7`; the 0.5.6 release (2026-11-22) is the one that fixes Godot 4.8.
  (`godot-rapier-physics#671` notes 0.5.5 fails on 4.8 due to removed stub methods; 0.5.6 works.)
- **PoC built and ran here** (`/tmp/gdext_poc`):
  - `Cargo.toml`: `crate-type = ["cdylib"]`, `godot = { version = "=0.5.6", features = ["api-4-7"] }`.
  - `#[derive(GodotClass)] #[class(base=RefCounted, init)] struct WaterCore { ... }` +
    `#[gdextension] unsafe impl ExtensionLibrary for PocExtension {}`.
  - Build: `cargo build` — 1m22s cold (17 crates, includes `glam 0.32`), incremental fast.
  - `.gdextension`: `entry_symbol = "gdext_rust_init"`, `compatibility_minimum = "4.2"`,
    `linux.debug.x86_64 = "res://libpoc_ext.so"`.
  - Loaded in Godot 4.8 headless: `ClassDB.instantiate("WaterCore")` → `add(2,3) = 5`,
    `PackedByteArray` round-trip works. Log: `Initialize godot-rust (API v4.7.stable, runtime v4.8.stable)`.
  - Caveat: on a **fresh project dir** the class was not found until `godot --headless --import`
    generated `.godot/extension_list.cfg`; after that `--script` runs worked. (That headless `--import`
    printed a core dump after finishing; the generated files were valid. Re-test during scaffold;
    workaround: run import once, or ship/refresh `.godot/extension_list.cfg` in dev scripts.)
- No dotnet installed → C# is out. Pure GDScript for the simulation is a performance risk: the water
  sim is a 240×135 grid, 2 substeps per 60 Hz tick with a 9-point wave stencil plus flow advection,
  foam, wetness and particle/canvas painting. Rust handles this already at 60+ FPS with `opt-level=3`
  deps. `cargo test` proves the sim logic in Rust; `godot --headless` can host the Rust unit tests
  unchanged.
- All three existing crates (`crates/terrain_smooth` 19.5K, `crates/terrain_engine` 7.3K,
  `crates/water_beds` 5.3K) have **zero Bevy dependencies** (`Cargo.toml` confirmed) → directly
  usable as path dependencies from the Godot Rust core crate later.

## Coupling analysis of `WaterSim` (the big win)

The `impl WaterSim` block (`src/water.rs:2974-10203`, 7230 lines) is almost pure Rust:
- 0 uses of `Vec2/Vec3/Vec4`, 0 `bevy::` imports, 0 Bevy resources/commands/queries/time/assets
  inside the block (counted programmatically).
- Only `Handle<Image>` appears 14× — in the constructors `new / new_with_scene / new_blank` and
  `switch_scene` signatures/fields; `Image`/`Assets<Image>` appears once (`switch_scene` 2nd arg).
  The handles are stored but unused by the simulation itself.
- Methods present: constructors/rebuild/switch_scene, flow/packing (`pack_meta_rgba`,
  `pack_flow_rgba`, `pack_world_rgba`, `pack_sim_rgba`), physics (`step_physics_substep`,
  `inject_disturbance*`, `inject_wake_segment`), beach surf/wet-sand clocks (`advance_beach_surf_clock`,
  `advance_beach_wetness`, `inject_beach_wave`), waterfall flow, ocean swell, flora painting
  (`paint_*`, `generate_procedural_flora`), scene builders (`build_*_scene` for all 6 scenes),
  queries (`wading_depth`, `can_player_stand`, `can_player_enter`, `sample_flow_view`).
- Everything *outside* the impl that the sim needs (constants, palettes, rock/stone painters, SDFs,
  `river_*`, `beach_shore_y`, `bed_palette`, `paint_bed_pixel`, `BedStyle`, …) is `src/water.rs`
  lines ~1-2973; those helpers use Bevy math types only lightly (mostly `Vec4` for
  `sky_params_for_scene` and `f32` math) — easy to strip with a small shim or a manual pass.
- Bevy glue lives in `src/water.rs` ~10204-11100 (setup, hotkeys, scale, pointer input, sync) and
  the plugin at ~2354-2388 — this is what GDScript replaces.

## Proposed crate & API

Layout in the new project:

```
godot/
  project.godot
  scripts/            # GDScript: main scene, input, HUD, orchestration
  shaders/            # .gdshader ports
  rust_core/          # new crate: cdylib (GDExtension) + rlib (cargo tests)
    Cargo.toml        # godot 0.5.6 (api-4-7), glam, path deps later
    src/lib.rs        # GDExtension entry, WaterCore class
    src/water/…       # lifted WaterSim + helpers
  core.gdextension
  tests/              # headless Godot tests + parity scripts
```

`WaterCore` (RefCounted) surface (first slice):
- `new(scene: int)` (0=Cenote 1=River 2=Beach 3=Pond 4=Swamp 5=Ocean) + `switch_scene(scene)`
  (drop the `Assets<Image>` arg; in Bevy it repacks the same target images).
- Startup textures: `scene_rgba() -> PackedByteArray` (480×270 sRGB),
  `meta_rgba()`, `flow_rgba()`, `world_rgba()`, `sim_rgba()` (240×135), dimensions constants.
- Tick: `tick(dt: float)` — mirrors Bevy's FixedUpdate chain: emit ambient/waterfall/ocean/beach
  disturbances (`emit_ambient_and_waterfall_ripples`, `src/water.rs:10507-10696`) then
  `step_physics_substep` × `SIM_SUBSTEPS=2`.
- Per-frame sync: `pack_sim()` → bytes; `pack_flow_if_dirty()` → bytes or empty; getters
  `elapsed()`, `scene_kind()`, `flora_seed()`, `beach_wet_dirty()`, `scene_revision()`.
- Input: `inject_disturbance_view(x,y,r,s)`, `wake_segment(...)`, `splash(...)`.
- Queries for player/physics: `wading_depth(x,y)`, `can_player_stand/enter(...)`, `sample_flow(x,y)`.
- Later: expose `SkyState` math, terrain chunk generation, frames/canvas painting for particles,
  fish, critters and player art (all Rust-side, zero Bevy deps after extraction).

Data transfer cost: sim 240×135×4 = 129.6 KB per tick copied to a `PackedByteArray`; flow
480×270×4 = 518 KB only when wet/waterfall changes; startup 4 × 518 KB. Trivial at 60 Hz.
GDScript side: `Image.create_from_data(w,h,false,Image.FORMAT_RGBA8,bytes)` +
`ImageTexture.update(img)` (or `ImageTexture.create_from_image` once + `.update`). Verified API names
exist in 4.8 docs; test in scaffold.

Fallback if GDExtension breaks later: port only the sim hot loops to GDScript; do not start there.

## Build / dev loop

- `cargo build --manifest-path godot/rust_core/Cargo.toml` → `target/debug/libgodot_core.so`.
- `godot --headless --path godot --import` once (registers extension; re-run after `.gdextension`
  changes if needed), then `godot --path godot` to run, or headless tests.
- `cargo test --manifest-path godot/rust_core/Cargo.toml` for simulation invariants (ported tests).
- Release: `cargo build --release`; ship `libgodot_core.so` in the export; `.gdextension` release path.

## Risks

- godot-rust 0.5.6 API drift for 4.8 (PoC loaded fine; watch for ClassDB method lookups at runtime).
- Headless `--import` exit crash (cosmetic so far) — investigate if it breaks scripts.
- Extracting `src/water.rs` must be done carefully (copy + adapt; keep the Bevy repo untouched as
  reference). Tests from `src/water.rs` (and `crates/*/tests`) can be carried over to prove parity.
