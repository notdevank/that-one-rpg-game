# 11 — Pure-GDScript core port (no Rust / no GDExtension)

User decision (2026-12-28): **no Rust anywhere in the Godot game** — everything native
Godot script (GDScript + GDShader). The Rust GDExtension (`godot/rust_core`, `core.gdextension`,
`bin/libgodot_core*.so`) is being replaced by GDScript classes with the **same public APIs**,
then deleted. The original Bevy repo (src/crates) and the lifted Rust source in
`godot/rust_core/src/**` stay as read-only translation references until the port is done.

## Targets

| Old (Rust) | New (GDScript) | API reference | Reference source |
|---|---|---|---|
| `WaterCore` GDExtension | `class_name WaterCore` → `scripts/water_core.gd` (+ `scripts/water_core_*.gd`) | `docs/research/04b-core-api.md` (+ `reset_waves()`) | `godot/rust_core/src/water/mod.rs` (10.2K lines, Bevy-free lifted `WaterSim`), `src/water.rs` |
| `WorldCore` GDExtension | `class_name WorldCore` → `scripts/world_core.gd` (+ `scripts/terrain/ts_*.gd`) | `docs/research/09-world-core-api.md` | `crates/terrain_smooth/src/*.rs` (14.6K, std-only) + `godot/rust_core/src/world/*.rs` (queries/movement/water depth wrappers) |

Consumers (must keep working unchanged): `scripts/world.gd` (host: `core.start(seed)`,
`find_spawn`, `bake_tile`, `set_tile_colliders`, `clear_tile_colliders`, `clear_colliders`,
`height_at`, `screen_y_at`, `biome_at`, `tier_at`, `water_depth_at`,
`terrain_seed_biome_name`, `find_biome_sample`), `scripts/world_player.gd`
(`height_at`, `water_depth_at`, `biome_at`, `is_cliff_at`, `gradient_at`, `move_explorer`,
`solid_blocked`, `water_flow_at`), `scripts/water_scene.gd` (all `WaterCore` methods),
world overlay layers (`host.core` query methods).

## Golden references (targets for the GDScript ports)

- Fixed scenes: `tests/golden/<scene>/` — `scene.rgba` (480×270 sRGB bytes), `meta.rgba`,
  `flow.rgba`, `world.rgba` (480×270 linear data), `sim.rgba` (240×135), plus
  `flow_t60/t180.rgba`, `sim_t60/t180.rgba` after 60/180 ticks of the Bevy FixedUpdate chain
  (dt = 1/60). `tests/golden/manifest.json` has sizes/hashes + per-scene metadata.
  (`tests/golden/.gdignore` exists: read files with `FileAccess`, not `load()`.)
- World: `tests/golden/world/manifest.json` + `seed{N}_t{tx}_{ty}_pixels.rgba` /
  `_relief.rgba` (256×256×4 each) — seeds 7 and 42, 3×3 tiles around spawn, 25 query points
  (z, screen_y, biome, cliff, tier, water_depth, gradient, flow), 80-step `move_explorer`
  sequence, collider check. Schema documented in the JSON itself.
- The Rust `godot/rust_core` build is still present right now (so goldens can be reproduced if
  needed via `cargo test` / headless scripts), but must not be referenced by the final game.

## Conventions for the terrain port (`scripts/terrain/`)

- `ts_hash.gd` (`TsHash`), `ts_noise.gd` (`TsNoise`), `ts_biome.gd` (`TsBiome` data/tables),
  `ts_field.gd` (`TsTerrain` = `SmoothTerrain`, `TsSample` = `Sample`), `ts_hydro.gd`,
  `ts_paint.gd` (`TsPaint`), `ts_props.gd` (`TsProps`), `ts_grass.gd` (`TsGrass`, G1 grass
  paint + stamps), `ts_reach.gd`, `ts_movement.gd`.
- Mirror the Rust function/field names (snake_case) 1:1 wherever practical so the modules
  compose without translation layers; pixel painting stays deterministic and integer-exact.
- Rust `f32` vs GDScript `f64`: GDScript floats are doubles. Do not fight it globally; keep
  the same formulas/order. Compare against goldens with a small mismatch tolerance initially
  (report exact mismatch counts), then tighten if practical.
- Performance matters: avoid per-pixel Dictionary/object churn, prefer Packed* arrays and
  local typed vars, hoist constants/lookups out of loops, avoid allocations inside frame loops.
  Tile baking (`bake_tile`) must be **thread-safe** (no scene tree / node access; pure math on
  its own data) so the world streamer can run it on `WorkerThreadPool` tasks later. Measure
  and report: ms per tile bake (256×256), ms per query, `start(seed)` ms.
- If a helper is genuinely too slow in GDScript, note it with measurements (do not silently
  drop detail); the lead may later move that piece into a GDShader (native Godot).

## Verification targets

- `scripts/water_core.gd`: `tests/test_water_core.gd` compares all six scenes: t=0
  scene/meta/flow/world/sim, and sim/flow after 60/180 ticks (byte-identical ideally, else
  report diffs). Benchmark `tick()` ms.
- `scripts/world_core.gd`: `tests/test_world_core.gd` compares vs `tests/golden/world`:
  spawn, tile pixels/relief/props for both seeds, queries, movement sequence, colliders;
  benchmark boot/tile/query.
- Both must run headless: `godot --headless --path godot --script tests/<test>.gd`.
