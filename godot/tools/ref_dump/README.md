# ref_dump — golden reference dumper

Standalone Rust crate that produces deterministic reference data under
`godot/tests/golden/` from the **unmodified** Bevy source files.

Nothing in the Bevy repo (`src/`, `crates/`, `Cargo.toml`, `README`) is touched. The crate
has its own `[workspace]` table so it is not pulled into the Bevy workspace, and its build
target dir lives at `godot/tools/ref_dump/target/` (do **not** point it at `/tmp`; `/tmp` is
a ~2 GB tmpfs here and a fresh Bevy build needed ~1.9 GB in `target/` after reuse / >10 GB
cold).

## Why it does not depend on the `pixel_water_sim` lib target

The game's lib target currently fails to compile because of an unrelated untracked module:
`src/smooth_terrain/water_world.rs:290` (`E0599: no method named in_set found for fn item
update_world_water`; the prebuilt `target/release/pixel_water_sim` predates it). Instead of
touching the Bevy repo, `src/lib.rs` here `#[path]`-includes **only the original files the
dumper needs**, unmodified:

* `src/water.rs` → `ref_dump::water` (WaterSim, scene builders, packing, physics; it pulls
  in `src/sky_pass.rs` and `src/world_fx.rs`)
* `src/sky_pass.rs`, `src/world_fx.rs`, `src/sky.rs` → included as modules
* `src/player_art.rs` → `ref_dump::player_art`
* `src/terrain/art.rs` → `ref_dump::terrain::art` (only `SpriteImage`/`Facing` are used);
  its three atlas helpers (`rock_atlas`, `grass_atlas`, `flora_atlas`) are stubbed in
  `src/terrain/mod.rs` because only `prop_sprite` calls them and the dumper never does.

Dependencies: `bevy 0.20` with the same `["2d", "ui"]` features as the game (so the cached
artifacts are reused), `image` (png), `terrain_engine` (path), `sha2`.
When the game's lib compiles again, this crate can be switched back to a plain
`pixel_water_sim = { path = "../../.." }` dependency, but the output would be identical.

## Regenerate the goldens

```bash
cd "/home/devank/Projects/that one rpg game/godot/tools/ref_dump"
CARGO_TARGET_DIR="$PWD/target" cargo build --release --offline   # only if not built yet
CARGO_TARGET_DIR="$PWD/target" ./target/release/ref_dump all      # scenes + player
# or: ./target/release/ref_dump scenes   # water only
#     ./target/release/ref_dump player   # player art only
#     ./target/release/ref_dump all --out /some/tests/golden
```

Output root defaults to `godot/tests/golden/` relative to the crate
(`../../tests/golden`). The dumper is deterministic: fixed `dt = 1/60`, fixed tick chain,
no wall-clock, no threads, no custom seeds — rerunning produces byte-identical files and
hashes (verified: 425 files identical across two runs).

Measured timings on this machine (12 threads):

| Step | Time |
|---|---|
| cold `cargo build --release` of all Bevy deps up to the game lib's failing module | 1055 s (17.6 min; failed on `src/smooth_terrain/water_world.rs`, not used) |
| minimal-lib + bin build reusing that target dir | 21 s + 2 s |
| `./target/release/ref_dump all` | 1.3 s |

## What it dumps

### Water scenes (`scenes` mode → `godot/tests/golden/<scene>/`)

For each of the six scenes in enum order — `cenote` (0), `river` (1), `beach` (2),
`pond` (3), `swamp` (4), `ocean` (5):

| File | Dims | Contents |
|---|---|---|
| `scene.rgba` (+`.png`) | 480×270 | `WaterSim::terrain_rgba` (baked scene/terrain art) |
| `meta.rgba` (+`.png`) | 480×270 | `pack_meta_rgba`: R solid, G depth, B refl_dist, A shadow |
| `flow.rgba` | 480×270 | `pack_flow_rgba` at t=0 (R flow_x, G flow_y, B speed/exposure, A obstacle foam; scene-specific: Beach live wetness in A on sand, Swamp is the duckweed/algae map, Cenote is waterfall flow in R inside the waterfall box) |
| `world.rgba` (+`.png`) | 480×270 | `pack_world_rgba`: R height_px, G gloss, B kind_code, A canopy density (nonzero for all scenes except ocean in the current source — the doc comment in water.rs is stale) |
| `sim.rgba` (+`.png`) | 240×135 | `pack_sim_rgba` at t=0: R wave height, G dh/dx, B dh/dy, A foam |
| `flow_t60.rgba`, `sim_t60.rgba`, `sim_t60.png` | as above | after 60 fixed ticks (1.0 s) |
| `flow_t180.rgba`, `sim_t180.rgba`, `sim_t180.png` | as above | after 180 fixed ticks (3.0 s) |

`manifest.json` (at `godot/tests/golden/manifest.json`) records the schema, dims, per-scene
`index`, `water_scene_kind`, `display_name`, `shader_mode`, `player_start`, `flora_seed`
(decimal string + hex), `scene_revision`, `sky_params` (from `sky_params_for_scene`), and
for every file `{path, w, h, bytes, sha256}` (SHA256 over raw RGBA bytes; `path` is relative
to `godot/tests/golden/`). `ticks[]` carries `flow`/`sim` entries + `elapsed` per mark.
Scene totals: 54 raw files (6 × 9), 24 PNG previews, 426 files incl. player, 24.26 MB.

Per-scene initial disturbances from `setup_water_scene` (`src/water.rs` ~10460-10500) are
reproduced after `WaterSim::new_with_scene`, so tick 0 matches the running game's first
state. `step_physics_substep` is **public**, as are `seed_waterfall_foam`,
`advance_beach_surf_clock`, `advance_ocean_swell_clock`, `advance_beach_wetness`,
`advance_waterfall_flow`, `inject_disturbance*`, `inject_ocean_swell`, `inject_disturbance_view`,
`next_rand_f32`, `view_to_sim`, `idx`, and all timers/fields, so nothing needed private access.
The 60/180-tick states replicate the game's only `WaterSim` fixed chain
`(emit_ambient_and_waterfall_ripples, step_water_physics).chain()` at 60 Hz × 2 substeps:
a faithful copy of `emit_ambient_and_waterfall_ripples` (omitting only the render-only
`RockSmashEvent` push) followed by `SIM_SUBSTEPS × step_physics_substep(cfg)` +
`advance_beach_wetness(dt)` + `advance_waterfall_flow(dt)`; `cfg = WaterConfig::default()`.

**Scope of the tick goldens**: headless `WaterSim` ambient + scene clocks + physics only.
The live game additionally injects disturbances from `player.rs`, `particles.rs`,
`waterflock.rs` (fish) and `critters.rs`, and those make live states differ from these
goldens; nothing of that is included here (no input, no fish/critters, no pointer).
These goldens are the target for the ported Rust core's `tick()` + pack outputs with the
same default config.

### Player art (`player` mode → `godot/tests/golden/player/`)

- `atlas.rgba` + `atlas.png`: 120×3328, cell 20×32, 6 cols × 104 rows,
  `row = anim_index * 8 + dir_index`, `col = frame`; unused cells transparent.
  Anim order: Idle, IdleBlink, IdleLook, Walk, Run, Turn, JumpTakeoff, JumpRise,
  JumpApex, JumpFall, Land, SwimIdle, Swim.
  Dir order (clockwise from Down): down, down_left, left, up_left, up, up_right, right, down_right.
- `sheets/<anim>.png`: per-anim 4× contact sheet, rows = dirs (8), cols = frames, cell 80×128.
- `frames/<anim>/<dir>_<frame>.png`: every individual 20×32 frame (312 PNGs total).
- `shadow_0/1/2.rgba` + `.png`: contact shadows 18×6, 14×5, 10×4, soft alpha `[12,18,28]`
  with A ∈ {104, 76, 44}.
- `player/manifest.json`: schema, cell, anchor, dirs with flags, per-anim
  `{name,index,frames,looping,base_offset_y,sheet,frame_files_dir}`, atlas entry with sha256,
  shadow entries with sha256. Paths are relative to `godot/tests/golden/player/`.

Frame counts per anim: Idle 4, IdleBlink 1, IdleLook 2, Walk 6, Run 6, Turn 2,
JumpTakeoff 2, JumpRise 1, JumpApex 1, JumpFall 2, Land 2, SwimIdle 4, Swim 6
(39 frames × 8 dirs = 312). Looping: Idle, Walk, Run, JumpRise, JumpApex, JumpFall, SwimIdle, Swim.
Anchor: bottom-centre (20×32). Frames come from `pixel_water_sim::player_art::frame(anim, Dir8,
frame_index)` and `shadow_frame(0..=2)`. The existing bin `src/bin/player_sheet.rs` was **not**
re-run; its pre-generated output already sits in `target/terrain_previews/`
(`player_animation_sheet_1x.png`, `player_anim_*.png`) and is the same art, but this dumper
is the machine-readable source of truth.

## Comparison

```bash
python3 godot/tests/golden/compare.py \
  godot/tests/golden/beach/scene.rgba path/to/candidate_scene.rgba
# or against a PNG:
python3 godot/tests/golden/compare.py \
  godot/tests/golden/beach/scene.png path/to/candidate.png --diff-out /tmp/diff.png
```

Prints mismatch count, max channel diff, mean abs diff and first mismatch; exit code 0
match, 1 mismatch, 2 error. `--threshold N` tolerates per-channel diffs ≤ N; `--json` for
machine output; `--diff-out` writes an 8× amplified diff PNG. Golden `.rgba` dimensions are
looked up in `manifest.json`; candidate `.rgba` reuses the golden's dimensions.
