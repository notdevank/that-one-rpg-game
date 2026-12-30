# Emerald Cenote Lagoon — Godot 4.8 port (2D, same art style)

Godot 4.8 port of the Bevy 0.20 game in this repository, keeping the **exact 2D pixel-art
style** (480×270 virtual canvas, nearest filtering, integer scaling, same shaders/art).
The original Bevy repo remains untouched as reference; this folder is the new game.

## Run

```bash
godot --path godot
```

- **Main game** = the infinite smooth-terrain RPG world (`scenes/main.tscn` → `scripts/main.gd` →
  `scripts/world.gd`): seeded world, streamed 256×256 terrain tiles, y-sorted props + 8-dir
  explorer, terrain-aware camera/zoom, prop collisions, HUD.
- The six fixed 480×270 water scenes remain as a development test bed:
  `godot --path godot -- --water-scene [--scene 0..5]`.

### World controls

`WASD`/arrows move · `Shift` sprint / fast swim · `Space` hop · wheel zoom · MMB reset zoom ·
`N` next seed · `R` random world · `B` next biome · `H` hide HUD ·
FX keys (from the Bevy terrain game): `P` pause day cycle · `[`/`]` scrub time · `\` noon ·
`T` mood · `F` relief · `E` shadow mode · `J` clouds · `Q` sway mode · `G` bloom mode ·
`L` god rays · `K` glow lights · `U` rim light · `I` grade/vignette · `O` fireflies ·
`Y`/`M` wind · `,`/`.` shadow softness · `Z` all FX.

### Water test-bed controls

`1`–`6` scenes · `Tab` cycle · `WASD` wade/swim · `Shift` sprint · `Space` jump · click/drag
ripple · right-click heavy splash · `C` caustics · `B` bayer dither · `T` ambient · `R` reset
waves · `F` world FX · `P` cycle · `[`/`]` time · `\` noon · `H` HUD · `+`/`-`/`0` scale.

## Build

- **Rust core (GDExtension)** — `godot/rust_core`, crate `godot-core`, godot-rust (`godot`
  0.5.6, `api-4-7`). Provides `WaterCore` (fixed-scene `WaterSim`) and `WorldCore`
  (`terrain_smooth` world: tiles/props/queries/movement).
  ```bash
  bash godot/rust_core/build.sh release   # -> godot/bin/libgodot_core.release.so (used by core.gdextension)
  cargo test --manifest-path godot/rust_core/Cargo.toml
  ```
  Run `godot --headless --path godot --import` once after adding the extension (it generates
  `.godot/extension_list.cfg`; harmless abort at exit on this machine).
- **Shaders** — all `.gdshader` files under `godot/shaders/` are generated from the Bevy WESL
  sources by `godot/tools/wesl_to_gdshader.py`:
  ```bash
  python3 godot/tools/wesl_to_gdshader.py --all --check   # verify up to date
  python3 godot/tools/wesl_to_gdshader.py --all           # regenerate
  ```
- **World prop atlas data** — `godot/tools/world_bake` generates `godot/assets/world/manifest.json`
  + atlas PNGs from the Bevy art code; `godot/tools/ref_dump` dumps the Bevy reference goldens
  (`godot/tests/golden/`).

## Tests (headless)

```bash
godot --headless --path godot --script tests/check_shaders.gd     # 18/18 shaders compile
godot --headless --path godot --script tests/test_world_main.gd   # main world smoke
godot --headless --path godot --script tests/test_world_player.gd # 580 checks
godot --headless --path godot --script tests/test_world_light.gd  # lighting/relief layer
godot --headless --path godot --script tests/test_world_prop_fx.gd
godot --headless --path godot --script tests/test_world_water_layer.gd
godot --headless --path godot --script tests/test_player.gd       # fixed-scene player (269)
godot --headless --path godot --script tests/test_hud.gd          # (90)
godot --headless --path godot --script tests/test_sky_state.gd
godot --headless --path godot --script tests/test_game.gd         # fixed water scenes smoke
```

Deterministic windowed capture (saves a 480×270 PNG; root viewport is the 480×270 canvas):

```bash
godot --path godot -- --capture /tmp/world.png --warmup 8 --seed 42 [--no-hud]
godot --path godot -- --water-scene --scene 2 --capture /tmp/beach.png --warmup 6 --no-hud
```

## Layout

```
project.godot          480×270, stretch viewport/keep/integer, nearest, HDR 2D
scenes/main.tscn       main game root -> scripts/main.gd
scripts/main.gd        entry: world.gd (default) or water_scene.gd (--water-scene)
scripts/world.gd       main world: tiles streaming, camera, player, HUD, post-process
scripts/world_tiles.gd / world_visuals.gd / world_camera.gd / world_player.gd / world_hud.gd
scripts/water_scene.gd ... fixed-scene host (water_canvas, sky_layer, world_fx_layer, ...)
scripts/player.gd ...  fixed-scene 20×28 procedural player
shaders/               generated GDShader ports (.gdshader) of the WESL sources
rust_core/             GDExtension crate (WaterCore + WorldCore), Cargo tests
assets/world/          prop manifest + flora/grass/rock atlases
assets/player/         8-dir explorer atlas (120×3328) + manifest + shadow frames
tests/                 headless tests + golden reference data (not imported by Godot)
tools/                 wesl_to_gdshader.py, world_bake/, ref_dump/ (not imported by Godot)
docs/research/         research memos, shader uniform tables, per-system port notes
docs/screenshots/      captures of the port
```

`tests/`, `tools/`, `docs/` and `rust_core/` carry `.gdignore` so Godot imports only the
game's own assets (icon + world atlases + player atlas).

## Status / reference notes

- Research + decisions: `docs/research/00-synthesis.md`; pipeline 01/01b; shader translation
  02/02b; support passes 03; Rust core 04/04b; fixed-scene entities 05/05b/05c; terrain 06/09;
  verification 08/08b; world core 09-world-core-api; world shaders 09c; world player 09d;
  world art 09b; world lighting 10; prop FX 10b; world water 10c.
- Verified: fixed water scenes land pixels byte-identical to Bevy goldens (raw post), final
  post matches Khronos PBR Neutral; WaterCore sim outputs byte-identical for all 6 scenes at
  t = 0/60/180 ticks; fixed-scene player sprite byte-identical (269 checks); world player
  580 checks incl. real WorldCore.
- In progress: world lighting/relief/sky layer, prop shader FX (sway/shadows/reflections/
  occlusion), live world water overlay; later weather, fire, world life, seed prompt.
