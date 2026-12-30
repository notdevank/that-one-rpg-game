# Fire & flame — campfires in the open world

Status: implemented 2026-12-28 for the smooth-terrain RPG (`--bin terrain`). Static previews:
`target/fire_previews/` (`cargo run --release --bin fire_preview`). No GUI playtest was run
(project rule: the user gives feedback after playing); the headless runtime smoke test and
the pure placement / art tests are the automated gate.

## 1. What this adds

A complete fire layer for the 3/4 top-down RPG world:

- **Five campfire stacks** built from Pixel Crawler's bonfire sheets: three coal beds
  (stone ring, rock mound, ember pile) × large / small flame combinations, each animated at
  8 fps from 4-frame sheets with out-of-phase secondary lick and coal frames.
- **Deterministic placement** around the endless world: 1–2 visible fires in a typical
  480×270 view, always on dry, gentle, stable ground, plus a guaranteed **starter hearth**
  near each curated seed's spawn so a new world opens with fire in sight.
- **Campfire clearings**: scatter props whose base falls inside a fire's footprint (tree
  trunks beside the fire or directly in front of it in a 32×150 px camera-side corridor, bushes,
  rocks, reeds, glowcaps, and grass/flowers directly under the stones) are skipped when the tile
  loads — fire never grows out of a bush or hides behind a tall trunk, and no collider is
  left behind for a prop that was removed.
- **Rising embers**: pooled 1×1 / 2×2 pixel sparks that cycle deterministic lanes, step down
  the 7-colour flame ramp, drift with the live weather wind and stop in rain / snow.
- **Warm firelight**:
  - a 6-band Bayer-dithered additive ground pool around the nearest two campfires
    (`bonfire` + `lights_b` in `shaders/atmosphere.wesl`), tuned so a pool reads at noon and
    grows strong at twilight / night;
  - a tiny HDR core at the flame centre that blooms on the game camera's existing HDR bloom;
  - warm point-light bounce on nearby shader-driven props (glowcaps remain cool cyan; the
    nearest source wins, warm orange for fire).
- **Night-bright flames**: the night tint sits at z 5.0 and darkens the y-sorted base,
  smoke and first flame copy. A duplicate flame-only layer at z 5.4 (SideL → SideR → Main
  ordered in 0.0001 z steps) is drawn above the tint with alpha equal to the night tint's
  own alpha, so the fire stays vivid while the base is lit by the additive pool. The
  duplicate is a fixed-z overlay by design (it must clear the tint at 5.0 / weather flash at
  5.3); see Known limits for the y-sort trade-off.
- **Weather coupling**: live wind moves embers; precipitation damps the firelight (up to
  40 %) and hides embers above 50 % precipitation.

## 2. Art provenance & composition

Sources (already in the repo): `assets/Pixel Crawler - Free Pack/Environment/Structures/Stations/Bonfire/`
by **Anokolisa** (Pixel Crawler Free Pack, see `Terms.txt`: free for commercial projects,
may be altered, may not be resold as an asset pack). The sheets are embedded with
`include_bytes!` in `src/smooth_terrain/fire_art.rs` and decoded once; nothing is loaded
from disk at run time and the source PNGs are never resampled.

| Sheet | Cell | Frames | Role |
|---|---|---|---|
| `Bonfire_01-Sheet.png` | 32×32 | 4 | Stone ring coal bed (grow 0) |
| `Bonfire_02-Sheet.png` | 32×32 | 4 | Rock mound coal bed (grow 0) |
| `Bonfire_08-Sheet.png` | 32×32 | 4 | Low ember / brush pile (grow 10) |
| `Fire_01-Sheet.png` | 32×48 | 4 | Main bonfire tongue (with the pack's flying sparks) |
| `Fire_02-Sheet.png` | 32×48 | 4 | Small tongue for side licks / brush fires |
| `Smoke-Sheet.png` | 32×48 | 4 | Low-alpha smoke wisp (alpha ≤ 36/255) |

The pack's 7-colour flame ramp (`FLAME_RAMP`) drives the preview sheets' glow math and the
ember palette; two project-authored spark colours (`EMBER_GOLD`, `EMBER_HOT`) sit above it
so 1 px embers read on any ground.

Layer stacks (`src/smooth_terrain/fire_art.rs`):

| Style | Layers (role, sheet, dx, dy, phase, flip) |
|---|---|
| Stone ring / rock mound — **large** | Base (`Bonfire_01`/`02`, 0, 0, phase 0) · Smoke (0/1, 0, 1) · SideL (`Fire_02`, −6 / −5, +4, phase 1, flipped) · SideR (`Fire_02`, +10 / +11, +4, phase 3) · Main (`Fire_01`, 0 / +1, +4, phase 0) |
| Stone ring / rock mound — **small** | Base · Smoke · SideL (`Fire_02`, −6 / −5, +4, phase 1, flipped) · Main (`Fire_02`, 0 / +1, +4, phase 0) |
| Ember pile — **brush fire** | Base (`Bonfire_08`, +1, −10) · Smoke (+1, −10, phase 1) · SideL (`Fire_02`, −5, −6, phase 2, flipped) · Main (`Fire_02`, +1, −6, phase 0) |

Coordinates are local Y-up px from the campfire's ground contact point; the cell bottom is
anchored at `dy`. Flame cells carry ~15 transparent rows below the visible flame, so a cell
bottom at `y = +4` puts the visible flame bottom ≈19 px above the ground inside the ring.
Frame index = `floor(t · 8 + phase) mod 4`; the phase offsets make the coal bed, main flame
and two side licks cycle out of step so the 4-frame sheets play as a longer-feeling loop.

Provenance: the pack sheets are third-party Pixel Crawler assets (permitted under the pack
terms); the layer layout, composite math, ember sim, lighting, placement, prop clearing,
runtime and previews are project code. No AI-generated imagery is involved.

## 3. Placement & streaming (`src/smooth_terrain/fire.rs`)

- **Cells**: `FIRE_CELL_PX = 288`, `FIRE_CHANCE = 0.55`. A hashed jittered point inside the
  cell must pass:
  - not water (`is_water`), off the beach / river bank (`coast < −0.085`, `river ≥ 1.28`);
  - gentle slope (`slope_mag ≤ 1.15`);
  - a stable 21×21 px pad (heights at ±10 px differ ≤ 5 px from the centre) so the ring
    never floats on a cliff lip.
- **Style**: biome weights bias the base (stone rings in meadow / autumn / savanna; rock
  mounds in cold, wet, rocky biomes and desert; ~12 % ember piles); ring / mound bases take
  the large flame 58 % of the time.
- **Starter hearth**: up to 30 deterministic candidates on rings 58 / 82 / 106 px around
  `find_spawn()`, first valid one wins, always with the large flame when its base allows it.
  A regular fire within 76 px suppresses the hearth; suppression is resolved **once per
  seed** inside `FireSiteCache::ensure_seed` (3×3 cells around the starter, cached) so
  `collect()` and `sites_for_tile()` always agree on whether the hearth exists.
- **Cache**: `FireSiteCache` caches per-cell results and the starter per seed, so terrain
  sampling happens once when a cell enters view. `collect()` is deterministic and bounded;
  `sites_for_tile()` powers prop clearing with the same cache.
- **Collection pads & occlusion**: `collect()` keeps fires whose base is up to 92 px (x) /
  96 px (y) outside the view, matching the 44 px additive pool and 92 px prop-bounce reach;
  the atmosphere pass accepts fires up to 48 px outside the view. `update_fire` drops sites
  whose base is hidden behind nearer terrain (`TerrainRelief::occludes_screen(site.x,
  site.screen_y, site.z)`), so a fire behind a foreground ridge never paints over the
  mountain face (base-level test, not per-pixel).
- **Pool**: 24 roots × (5 layer sprites + 3 night overlays + 6 embers) spawned once at
  startup; the update system assigns visible sites to stable slots (slots keep their site
  while it stays visible) and never spawns / despawns entities in play.
- **Y-sort**: root depth = `world_y + ground_z`, z = `SPRITE_Z_BASE + (depth − cam_y)·0.001`,
  matching scatter props and the explorer; root x/y are pixel-snapped relative to the
  snapped camera.
- **Embers**: 6 lanes per fire, independent 1.35–1.90 s periods, 78 % active duty, per-cycle
  hash for position / rise / drift; ease-out rise 15–30 px; palette steps from 2×2 hot gold →
  gold → orange → red; wind drift `wind.x · 0.42 · u`; hidden when the fire is inactive or
  precipitation ≥ 0.50.
- **Animation phase**: each site starts its 4-frame / 8 fps loop at `site.seed` (0–0.5 s
  offset), so same-style fires never flicker in lockstep.
- **Flicker**: deterministic sum of three incommensurate sines in `0.76..=1.05`; multiplied by
  weather damp (`1 − 0.40·precip`) and published as `FireLights` samples.

## 4. Lighting integration

- `shader_fx::sync_atmosphere_fx` reads `FireLights` after `SmoothSet::Sync`, projects the
  nearest two fires (within 48 px of the view) into view-local px and writes:
  - `bonfire = (x, y, flicker · damp · (1.10 + 2.40·day + 0.35·twilight), bloom_boost)`;
  - `lights_b = (x, y, strength, 0)` for the second fire.
  The shader's first light already used `bonfire.z` as its strength; the second (`lantern B`)
  now uses `lights_b.z` when non-zero and keeps its slow lab pulse otherwise.
- `shader_fx::sync_prop_shaders` adds fire samples to the prop bounce-light candidates
  (`warm = true`, boost = flicker × damp); a nearby prop within 92 px receives
  `point_color = (1.00, 0.55, 0.24)` and a capped, 6-step quantized bounce, while glowcaps
  keep cyan.
- `atmosphere.wesl` keeps its existing pool / HDR core equations. Peak additive pool in
  linear terms is roughly 0.04 at noon, 0.09 at twilight and 0.16 at night;
  the HDR core is only gated on at dusk / night (`night + tw·0.55`), so the painted daytime
  palette stays clean.

## 5. Preview & verification

```bash
cargo run --release --bin fire_preview
# → target/fire_previews/
#   fire_sheet_day_3x.png / fire_sheet_night_3x.png     5 styles × 8 frames, 3×
#   fire_diorama_day_1x.png / _3x.png                   real seed-spawn window + fires
#   fire_diorama_night_1x.png / _3x.png                 night tint + pools + overlay
#   fire_closeup_day_6x.png / fire_closeup_night_6x.png 100×80 crop at 6×
cargo test --lib smooth_terrain::fire -- --nocapture
cargo test --lib smooth_terrain::runtime::tests::runtime_starts_and_streams_tiles_headless
```

The preview binary composes the exact `composite_frame` stacks (with the same per-site
phase offsets), uses the real
`FireSiteCache` / `ember_pose` / `prop_cleared_by_fire` functions, bakes real terrain tiles
with their props and world life, y-sorts the explorer and campfires, and approximates the
runtime's night tint, Bayer-dithered pool, HDR core and bloom skirt in linear colour for the
night diorama (night flame overlay at the same 0.72 alpha, pools on the nearest two fires,
the runtime's noon pool gain, embers below the additive pass).

Tests (all pure, no GUI):

- `fire_art`: sheets decode at the right cell sizes / alpha rules; base grow rows match
  `base_grow`; every style's 8-frame composite stays inside its 56×52 canvas, touches the
  ground row, rises above it and changes frames; phase wrapping.
- `fire`: cell determinism + ground validation over all curated seeds; starter hearth present
  or replaced by a visible suppressor on every curated seed (resolved hearth agrees with
  `collect`); cached collection stable + seed-scoped + bounded; first-view density ≤ 4
  regular fires; ember determinism, bounds (strong wind), colour steps, wind slant; flicker
  band + desync; prop-clearing footprint rules; tile clearing covers visible fires.
- Runtime headless smoke test: the starter hearth / nearby fire publishes at least one
  `FireLights` sample on the first Update pass after startup with the real `FirePlugin`.

## 6. Known limits / next

- Campfires are ambient landmarks: there is no cooking, resting, save-point, lighting-by-hand
  or interaction prompt yet, and no collider on the fire itself (walk-through).
- Fire sprites use a base-level terrain-occlusion test, not the per-pixel depth test of
  props / the explorer; a fire base hidden behind a ridge is removed as a whole.
- The night-bright flame duplicate sits at fixed z 5.4 above the night tint, so it does not
  y-sort against the explorer or props standing in front of it. The 32×150 px camera-side
  tree clearing keeps tall props out of the way; a player who walks through the fire can be
  drawn beneath the overlay flame at night.
- Only the nearest two fires receive additive ground pools / HDR cores; a third visible fire
  still draws its sprites, smoke and embers but has no pool.
- Rain / snow dims light and hides embers but adds no steam or hiss sound (the project has no
  audio system yet).
- Flame frames are fixed 8 fps and 4-frame sheets; live wind only shapes embers and the
  pool flicker, not the flame silhouette.
- WESL is not compiled headlessly; the first `--bin terrain` run is the GPU shader check.
