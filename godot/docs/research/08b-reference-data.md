# 08b — Reference data goldens for parity (Bevy WaterSim + player art)

Status: done by reference-parity (subagent of lead), from the unmodified Bevy source files.

This note documents the deterministic reference baseline used to verify the Godot port:

| Artifact | Path |
|---|---|
| Golden dumper crate (lib + bin + README) | `godot/tools/ref_dump/` |
| Golden data (426 files, 24.26 MB) | `godot/tests/golden/` |
| Water manifest | `godot/tests/golden/manifest.json` |
| Player manifest | `godot/tests/golden/player/manifest.json` |
| Image comparison script | `godot/tests/golden/compare.py` |
| Optional Bevy window captures + notes | `godot/tools/ref_capture/` |

No file in the Bevy repo (`src/`, `crates/`, `Cargo.toml`, `README`, …) was modified.

## How to regenerate

```bash
cd "/home/devank/Projects/that one rpg game/godot/tools/ref_dump"
CARGO_TARGET_DIR="$PWD/target" cargo build --release --offline   # only if not built
CARGO_TARGET_DIR="$PWD/target" ./target/release/ref_dump all      # scenes + player (1.3 s)
# modes: all | scenes | player ; optional --out DIR (default godot/tests/golden)
```

The build target dir is `godot/tools/ref_dump/target/` (not `/tmp`: the tmpfs there has only
~2 GB free and a cold Bevy build is much larger). Deps are already compiled there.

### Build workaround you must know about

The game's own library target currently **fails to compile** at
`src/smooth_terrain/water_world.rs:290` (`E0599: no method named in_set found for fn item
update_world_water`) — an untracked `smooth_terrain` module that post-dates the prebuilt
`target/release/pixel_water_sim`. The dumper therefore does **not** depend on the
`pixel_water_sim` lib; `godot/tools/ref_dump/src/lib.rs` `#[path]`-includes only the
unmodified original files it needs:

* `src/water.rs`, `src/sky_pass.rs`, `src/world_fx.rs`, `src/sky.rs`
* `src/player_art.rs`
* `src/terrain/art.rs` (only `SpriteImage`/`Facing`; its three atlas helpers are stubbed
  in `src/terrain/mod.rs` because only the unused `prop_sprite` calls them)

Bevy 0.20 is used with the same `["2d", "ui"]` features as the game so cached artifacts are
reused. If the game's lib is fixed later, the crate can switch back to a plain
`pixel_water_sim = { path = "../../.." }` dependency with identical output.

### Measured timings (12 threads)

| Step | Time |
|---|---|
| Cold deps build up to the game lib's failing module (`pixel_water_sim` itself never built) | 1055 s (17.6 min) |
| Minimal-lib rebuild reusing that target dir | 21 s |
| Bin rebuild after formatting fix | 2 s |
| `ref_dump all` run | 1.29 s |

### Determinism

Fixed `dt = 1/60`, fixed tick chain, no wall-clock, no threads, no custom seeds
(`flora_seed` is the constructor default). Verified by running twice and hashing everything:
**425 files byte-identical across runs**; every SHA256/byte size in both manifests was
re-verified against the files on disk (54 scene file entries + player atlas, 0 mismatches).

## Water goldens — schema and coverage

`godot/tests/golden/manifest.json`, schema `pixel_water_sim.water_golden/v1`:

```jsonc
{
  "schema": "pixel_water_sim.water_golden/v1",
  "dims": {"view": [480, 270], "sim": [240, 135]},
  "sim_fixed_hz": 60, "sim_substeps": 2,
  "tick_marks": [60, 180], "tick_dt_secs": 1/60,
  "tick_chain": "emit_ambient_and_waterfall_ripples + 2 x step_physics_substep + advance_beach_wetness + advance_waterfall_flow; initial disturbances applied before tick 0",
  "scene_order": ["cenote", "river", "beach", "pond", "swamp", "ocean"],
  "scenes": {
    "beach": {
      "index": 2, "water_scene_kind": "Beach",
      "display_name": "Sunlit Cove Beach", "shader_mode": 2.0,
      "player_start": [216.0, 82.0],
      "flora_seed": "4697087648", "flora_seed_hex": "0x0000000117f7dea0",
      "scene_revision": 1,
      "sky_params": [1.0, 0.78, 0.44, 1.0],
      "dims": {"view": [480, 270], "sim": [240, 135]},
      "files": {
        "scene": {"path": "beach/scene.rgba", "png": "beach/scene.png",
                  "w": 480, "h": 270, "bytes": 518400, "sha256": "137683fe…"},
        "meta":  {"path": "beach/meta.rgba",  "png": "beach/meta.png",  "w": 480, "h": 270, "bytes": 518400, "sha256": "…"},
        "flow":  {"path": "beach/flow.rgba",  "w": 480, "h": 270, "bytes": 518400, "sha256": "…"},
        "world": {"path": "beach/world.rgba", "png": "beach/world.png", "w": 480, "h": 270, "bytes": 518400, "sha256": "…"},
        "sim":   {"path": "beach/sim.rgba",   "png": "beach/sim.png",   "w": 240, "h": 135, "bytes": 129600, "sha256": "…"}
      },
      "ticks": [
        {"tick": 60,  "elapsed": 1.0,       "flow": {…flow_t60.rgba…},  "sim": {…sim_t60.rgba, png sim_t60.png…}},
        {"tick": 180, "elapsed": 2.999998,  "flow": {…flow_t180.rgba…}, "sim": {…sim_t180.rgba, png sim_t180.png…}}
      ]
    }
    // river, cenote, pond, swamp, ocean
  }
}
```

* All paths are relative to `godot/tests/golden/`. Raw files are **RGBA8, row-major,
  top-left origin, no padding**; `sha256` is over the raw RGBA bytes (not the PNG).
* `files.*` = t=0 (state right after `WaterSim::new_with_scene` plus the per-scene initial
  disturbances from `setup_water_scene`, before any tick).
* `ticks[]` = flow + sim after 60 and 180 fixed ticks (1 s / 3 s). `scene`, `meta`, `world`
  are static (not re-dumped per tick). `flow` changes over time only where live fields are
  packed: Cenote waterfall flow, Beach wetness (and any flow advection); River/Pond/Swamp/
  Ocean flow is byte-identical across ticks — verified by hash.
* Packing meanings are the `pack_*_rgba` doc comments in `src/water.rs`:
  * `meta`: R solid, G depth, B refl_dist (or wet-sand/lily-pad markers), A shadow.
  * `flow`: R flow_x, G flow_y, B speed/exposure, A obstacle foam; **Cenote** = waterfall
    flow in R inside the waterfall box; **Swamp** = baked duckweed/algae map
    (`view_swamp_veg`); **Beach** = live swash wetness in A on sand cells.
  * `world`: `[height_px, gloss, kind_code, canopy_density]`. In the current source this is
    nonzero for every scene **except ocean** (the "Pond only" comment in water.rs is stale);
    goldens record actual values.
  * `sim`: R wave height, G dh/dx, B dh/dy, A foam; solid cells = `[128,128,128,0]`.

### Scenes, seeds, sky params

Enum order verified: 0 Cenote, 1 River, 2 Beach, 3 Pond, 4 Swamp, 5 Ocean.
`flora_seed` is the constructor default (`0x2B992DD2 ^ (scene * 0x9E3779B9)`).

| Scene | idx | flora_seed (hex) | sky_params `(enabled, strength, tilt, perspective)` | shader_mode | player_start | scene sha256 (first 16) |
|---|---|---|---|---|---|---|
| cenote | 0 | `0x000000002b992dd2` | `[1.0, 0.70, 0.46, 1.0]` | 0.0 | (72,162) | `93e89bd7…` |
| river | 1 | `0x00000000b5ae546b` | `[1.0, 0.50, 0.44, 1.0]` | 1.0 | (112,224) | `30a0ef85…` |
| **beach** | 2 | `0x0000000117f7dea0` | `[1.0, 0.78, 0.44, 1.0]` | 2.0 | (216,82) | `137683fee76dc9f4…` |
| pond | 3 | `0x00000001f13f40f9` | `[1.0, 0.95, 0.52, 1.0]` | 3.0 | (240,236) | `adfcafd0…` |
| swamp | 4 | `0x000000025344cb36` | `[1.0, 0.55, 0.58, 0.92]` | 4.0 | (240,246) | `c398630f…` |
| ocean | 5 | `0x000000033c8c4d4f` | `[1.0, 0.85, 0.40, 1.0]` | 5.0 | (240,208) | `21acaf8a…` |

Beach (priority scene) hashes, full:

| File | bytes | sha256 |
|---|---|---|
| `beach/scene.rgba` | 518400 | `137683fee76dc9f48c0314d17d166cdcd6f05d2f2f678254d6c33ed0f558ef46` |
| `beach/meta.rgba` | 518400 | `3bbcbd77e092f510…` |
| `beach/flow.rgba` (t0) | 518400 | `6b50cb2c23728814…` |
| `beach/flow_t60.rgba` | 518400 | `7e67bcac873f4b69…` |
| `beach/flow_t180.rgba` | 518400 | `d12acef929ea6c65da2d11a2ea2073c5a371205e60715be89923758c8b86811d` |
| `beach/world.rgba` | 518400 | `8e9b06a0f5ff272d…` |
| `beach/sim.rgba` (t0) | 129600 | `aeb4d1f37a4ed38e5fc20ecf687c6615ab4597785bdc06a8283c42bd101d02af` |
| `beach/sim_t60.rgba` | 129600 | `4d39646ce6426d912b44d91ef0c01b53c77ec0b457c3082a4c885dc9cd9ed0cb` |
| `beach/sim_t180.rgba` | 129600 | `9a7d1dbaf0717ea72e0c81f4d00fad570e405b1fe92e1223c4794a10e3b49552` |

(Full hashes for every scene/file are in `manifest.json`.)

## What is covered / limitations

**Covered:** six scenes × initial state (scene, meta, flow, world, sim) + flow and sim at
60 and 180 fixed ticks; per-scene metadata above; all 312 player frames, 13 anim sheets,
atlas and 3 contact shadows.

**Not impossible — done:** `step_physics_substep` is public, as are all clocks/injectors,
`inject_disturbance_view`, `inject_ocean_swell`, `next_rand_f32`, etc. So tick states
needed no private access. The fixed-tick chain was replicated faithfully from
`emit_ambient_and_waterfall_ripples` + `step_water_physics` (the only `WaterSim` systems in
`FixedUpdate`), omitting only the render-only `RockSmashEvent` queue push.
`WaterConfig::default()` is used.

**Limitations:**
* **Headless ambient+physics only.** The live game also injects into `WaterSim` from
  `player.rs` (footsteps/wake/jumps), `particles.rs` (rain/ambient effects),
  `waterflock.rs` (fish) and `critters.rs`. Those are not part of these goldens (no player,
  no fish/critters, no pointer, no custom flora seed). Live-game sim states at 1 s/3 s will
  differ for that reason; the goldens are the parity target for the ported core's own
  `tick()` with the same chain.
* Only ticks 60 and 180 are dumped. Extending is a one-line change to `TICK_MARKS` in
  `godot/tools/ref_dump/src/main.rs` (edit + rebuild + rerun; ~25 s total).
* No user input scenarios, no scene-switch / `rebuild_with_flora_seed` goldens, no beach
  surf/waterfall dynamic-only fields beyond what `pack_*` exposes.
* The whole-scene **rendered** frame is not a data golden: goldens cover textures + sim
  buffers, not the WESL shader output/shadows/tonemapping. A Bevy framebuffer capture was
  attempted (see below) and is unusable for scene parity in this environment.
* `flow`/`world` have no PNG previews (raw RGBA only; `scene`, `meta`, `sim` and sim ticks do).

## Player art

Source: `src/player_art.rs` (`frame`, `shadow_frame`, `clip_names`), included via the same
`#[path]` lib. Output under `godot/tests/golden/player/`, manifest schema
`pixel_water_sim.player_golden/v1`:

* **Cell** 20×32, bottom-centre anchor; **8 dirs** in order down, down_left, left, up_left,
  up, up_right, right, down_right (indices 0..7, diagonals assembled from side bodies +
  front/back heads, left half mirror of right).
* **13 anims** with frame counts / looping:

| # | Anim | Frames | Looping |
|---|---|---|---|
| 0 | Idle | 4 | yes |
| 1 | IdleBlink | 1 | no |
| 2 | IdleLook | 2 | no |
| 3 | Walk | 6 | yes |
| 4 | Run | 6 | yes |
| 5 | Turn | 2 | no |
| 6 | JumpTakeoff | 2 | no |
| 7 | JumpRise | 1 | yes |
| 8 | JumpApex | 1 | yes |
| 9 | JumpFall | 2 | yes |
| 10 | Land | 2 | no |
| 11 | SwimIdle | 4 | yes |
| 12 | Swim | 6 | yes |

  39 frames × 8 dirs = **312 frames**.
* **Atlas** `atlas.png` / `atlas.rgba`: 120×3328, 6 cols × 104 rows, cell 20×32,
  `row = anim_index * 8 + dir_index`, `col = frame`, unused cells transparent.
  `atlas.rgba` sha256 `7fe543cfc481bd7e…`, bytes 1597440.
* **Contact sheets** `sheets/<anim>.png` (lowercase names): 4× nearest, rows = dirs,
  cols = frames, cell 80×128 (e.g. `walk.png` is 480×1024).
* **Individual frames** `frames/<anim>/<dir>_<frame>.png` (312 PNGs, lowercase anim).
* **Shadows** `shadow_0/1/2.png` + `.rgba`: 18×6, 14×5, 10×4; alpha bands 104/76/44 of
  `[12, 18, 28]`; `base_offset_y` 0.
* The existing `src/bin/player_sheet.rs` was not re-run; identical art already exists in
  `target/terrain_previews/` (`player_animation_sheet_1x.png`, `player_anim_*.png`). The
  dumper is the machine-readable source; `player-port` consumes
  `manifest.json` + `atlas.png` (its `atlas` block has both `path: atlas.rgba` and
  `png: atlas.png`; read the PNG).

## Bevy window capture attempt (optional task)

Tried twice (8 s and 14 s after launch): launched prebuilt `target/release/pixel_water_sim`
in the background, `sleep`, `grim /tmp/bevy_shot.png`, killed it. The game boots Sunlit Cove
Beach, niri tiles it on the right half (tile x=960..1920, content 960×~990) and the 480×270
canvas renders at **1× centered** in the tile — measured screen rect **x=1200..1680,
y=428..698** (player at logical 216,82 confirms it).

**Result: the playfield is a uniform dark navy** (mean RGB ≈ [12,26,38]) with only the
player, fish/critters, foam/sparkles and a few prop pixels visible; the baked
scene/terrain texture does not show, with no shader/GPU errors in the log (Vulkan, RTX
2050, HUD reads `Time 12:13`). So it is **not a usable visual-parity target** for the
scene; the data goldens are. Saved under `godot/tools/ref_capture/`:
`beach_reference_480x270.png` (canvas crop), `beach_reference_window.png` (window crop),
`beach_fullscreen_1920x1080.png` (raw grim), plus `README.md` with exact reproduction
commands/coordinates and the dark-playfield caveat. Useful only for HUD layout/player
scale/particle look. `beach_reference_480x270.png` deliberately left as captured (dark);
do not treat it as expected colors.

## compare.py (candidate vs golden)

```bash
python3 godot/tests/golden/compare.py <golden> <candidate> [--threshold N] [--json] [--diff-out PATH] [--quiet]
```

* Accepts raw `.rgba` (golden dims resolved via `manifest.json`; candidate `.rgba` reuses
  them) or PNG/JPG/BMP (PIL).
* Prints `MATCH`/`MISMATCH`, mismatch pixel count (per-channel abs diff > threshold),
  percent, channel mismatch count, max channel diff, mean abs diff and first mismatch
  (coordinates + golden/candidate RGBA). Exit 0 = match, 1 = mismatch, 2 = usage/IO error.
* `--diff-out` writes an 8× amplified diff PNG with mismatching pixels in red.
* Smoke-tested: `beach/scene.rgba` vs `beach/scene.png` → MATCH 0/129600; a 1-pixel
  channel +5 edit → MISMATCH 1/129600, max diff 5, first mismatch at (20,10); player frame
  PNG vs itself → MATCH.
