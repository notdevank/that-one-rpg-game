# Water Beds — Procedural Underwater & Shore Art

Status: current addition, v1 (2026-12-26). Owned by the project.
Crate: `crates/water_beds` (std-only) · preview: `src/bin/water_beds_preview.rs` · previews:
`target/water_beds_previews/`.

The painter supplies the **ground under and around every water body** in the RPG — riverbeds,
pond floors, beach shores, swamp beds and every related bed family — as original, code-authored
pixel art in the Pixel Crawler style contract (`docs/art-direction.md`). It is the art layer for
the terrain water milestone: a water body or terrain chunk asks for bed pixels by world position
and depth, and the painter answers deterministically.

## 1. Bed families (14)

Every family has its own palette, ground pattern, stone grammar, signature motifs and depth
read. `slug()` is the file/CLI name; `name()` is the label used by previews.

| # | Kind | slug | water body | material read & signature motifs |
|---|---|---|---|---|
| 1 | `Riverbed` | `riverbed` | flowing river | warm grey-brown sand with flow-aligned wavy ripples; 2–3 clustered gravel bars; blue-grey mossy slabs and boulders; clustered emerald waterweed tufts; 2–3 tapered waterlogged logs with end grain; leaf litter; leaf-free calm sand runs. |
| 2 | `Creekbed` | `creekbed` | clear creek | cool pale grey-green sand/gravel with tight ripples; rounded blue-grey pebble bars and bare channels between; cress tufts, leaf litter, the odd small twig; no shells. |
| 3 | `PondFloor` | `pond_floor` | still pond | murky tan-green silt/sand with broad contour-like wavy bands; olive-brown stones; smaller asymmetric pale lily-root bundles; duckweed mats; clustered waterweed; sunken leaves (≤2 twigs/logs); rare tiny fishbone. |
| 4 | `TarnBed` | `tarn_bed` | alpine tarn | cold pale blue-grey/ivory glacier-flour gravel and sand; a few big slate boulders with white only on top-left facet catches; ochre lichen chips (≤3); sparse cold waterweed, ribbed cones and pine-needle sprays; dark teal depth patches. |
| 5 | `SwampBed` | `swamp_bed` | blackwater swamp | dark mossy peat/silt with 25–35 % blackwater pool patches; 3–4 hero root tangles and a drowned log; clustered yellow-green duckweed mats; decayed leaves; ochre bog-iron nodules. Darkest warm palette, still four readable tones. |
| 6 | `MarshBed` | `marsh_bed` | reed marsh | flat olive/ochre mud banks and shallow water channels/pools; sedge/cattail clumps with rust seed heads (8–14 px); dry root stubs; sparse sprouts and puddle glints. No sand-ripple field. |
| 7 | `BeachShore` | `beach_shore` | beach shore | bright golden sand; faint shore-parallel arc ripples; a calm damp-sheen margin at `depth < 0.08` (mostly `ground[1]/[2]`, sparse damp pockets, sparse glints — never a striped band); drift-gated bed of bone/coral shells (scallop, spiral, clam); rare starfish; ≤2 driftwood logs; wrack/grass clusters. |
| 8 | `OceanSeabed` | `ocean_seabed` | coastal ocean | neutral sand-sage floor with patchy shore-parallel ripples; seagrass meadow patches (alternating emerald/teal blades); 2 coral bommies (staghorn/brain/fan/tube clusters in rose and mustard); teal reef stones; rare shells and starfish. |
| 9 | `TidePoolBed` | `tide_pool` | tide pool | mostly sea-teal slabs/cobbles with calm wet rock between; 2–3 pool islands holding coral branches, brain blobs and tube corals; magenta/pink pale-tipped anemones (8–10 px); coral/orange starfish, bone shells, sea-lettuce; few small pebbles. |
| 10 | `CenoteFloor` | `cenote_floor` | cenote / lagoon | luminous cream limestone sand with calm contour bands and slate-teal shaded holes (not painted water); pale limestone slabs; coral-rubble bits and bone shells; green/olive aquatic ferns; submerged pale roots. |
| 11 | `OasisBed` | `oasis_bed` | desert oasis | sienna/apricot wind-rippled sand patches; damp darker hollows; date-palm root tangles; date clusters; sparse green shoots; warm palette. |
| 12 | `PlungePoolBed` | `plunge_pool` | waterfall plunge pool | whitewater-washed slate/charcoal-blue boulders (20–30 px) in a rubble fan; pale slate sand with circular contour rings; moss cushions; a rare branch; sparse cold waterweed. |
| 13 | `HotSpringBed` | `hot_spring` | geothermal spring | travertine terraces: rounded wavy lobe steps in ivory/buff/brown bands with rust seep stains; flat aqua-grey mineral-pool interiors; travertine crust plates grouped along rims. No plants, leaves, wood or moss. |
| 14 | `FrozenLakeBed` | `frozen_lake` | frozen lake | smooth ice-blue/cream frozen ground with subtle cold bands; 4–6 ice-scoured boulders per 256²; straw frozen reeds and sticks (clustered, edge-weighted); a few leaves; glints. Coldest palette; `plant` never painted. |

## 2. Art contract

- **Style**: Pixel Crawler — bright, saturated classic 16-bit; flat faceted cel clusters with hard
  stepped boundaries; top-left sun; deep tones stay coloured (cool-shifted shadows, never pure
  black except the warm-umber `outline`). No anti-aliasing, no dithering, no soft gradients, no
  per-pixel static. `outline` is reserved for focal stones (8–18 px), logs and hard creatures;
  small pebbles and speckles are un-outlined 2-tone shapes (no bubble-wrap).
- **Value budget**: near-white (L > 215, glints excluded) measured 0–3.4 % per tile at 256²,
  depth 0.25 (target ceiling was 6–8 %); deep shadow planes present; ground uses 2–3 close
  tones + one low-contrast mottle; the brightest object in a crop should be a hero motif, not
  ground fill. Per-tile mix (ground / stones / details at 256², depth 0.25): Riverbed 70/22/7,
  Creekbed 71/20/7, Pond 69/21/9, Tarn 74/20/4, Swamp 75/17/7, Marsh 92/4/4, Beach 77/17/4,
  Ocean 70/21/7, Tide 50/36/7, Cenote 74/17/5, Oasis 79/15/4, Plunge 68/26/5, HotSpring
  85/12/3 (bands + pool colour count as ground), Frozen 88/7/4.
- **Composition**: calm surface with clustered detail — detail layers sit on low-frequency
  cluster masks (flow/shore-aligned beds, drifts, meadows, mats) with quiet gaps; seed changes
  both placement and the calm patch layout. Most tiles are ~65–92 % ground with 3–9 % detail
  pixels (TidePool is rock-dominant by design: ~50 % ground / 36 % stones / 7 % critters).
- **Palette purity**: each kind declares one `BedPalette` (11 fields, 38 colours: `ground[4]`,
  `stone[4]`, `pebble[3][3]`, `moss[3]`, `plant[3]`, `plant_alt[3]`, `leaf[3]`, `wood[3]`,
  `accent[4]`, `outline`, `glint`). Tones run dark → light; `pixel()` never returns a colour
  outside that kind's palette. Unit-tested.
- **World anchoring**: `pixel(seed, kind, x, y, depth)` is a pure function of its arguments —
  no RNG state, no globals, no files; `x` right, `y` down, fractional/negative coordinates
  legal. Stones, logs, tufts, shells, creatures and cluster masks live on hashed world-space
  cells, so neighbouring chunks agree pixel-for-pixel with no seams and no draw-order rules.
- **Depth**: `0.0` = waterline / dry shore, `1.0` = deep. Shallows (0–0.12) are the quiet
  margin (all detail gates ×0.5; no stones below 0.05). Detail windows per class: logs / twigs /
  driftwood / sticks ≤ 0.26, shells / starfish / coral / anemones / cenote rubble ≤ 0.36,
  pebbles / gravel ≤ 0.45, focal slabs and cobbles remain as deep silhouettes to 0.85; every
  detail is gone by ~0.62. Ground tones remap `0,1,2,3` → `0,0,1,2` at 0.42–0.72 and
  `0,0,1,1` at ≥ 0.72, keeping a faint deep mottle; stone tones cap 3 → 2 → 1.
  `BeachShore`'s `depth < 0.08` margin is a calm damp-sheen band (`ground[1]/[2]`, sparse
  `ground[0]` pockets, sparse glints); `HotSpringBed` falls back to banded ground into deep
  water. The crate does **not** bake water colour or water absorption — the game's water
  shader owns that pass.
- **No tile grid**: beds are painted in world space like the terrain; `256×256` preview tiles
  are only crops for review.

## 3. API and files

```rust
use water_beds::{BedKind, BedPalette, palette, pixel, paint_rect};

let px: [u8; 4] = pixel(seed, BedKind::Riverbed, world_x, world_y, depth); // opaque RGBA
let rect: Vec<u8> = paint_rect(seed, BedKind::PondFloor, x0, y0, w, h, |x, y| depth_at(x, y));
let pal: &BedPalette = palette(BedKind::BeachShore); // every colour the kind may emit
```

- `crates/water_beds/src/lib.rs` — public API (`BedKind`, `BedPalette`, `palette`, `pixel`,
  `paint_rect`) and module wiring.
- `crates/water_beds/src/palettes.rs` — the 14 palettes.
- `crates/water_beds/src/hash.rs` — deterministic hash / value-noise helpers (stdlib only).
- `crates/water_beds/src/ground.rs` — ground, ripples, gravel bars, cluster masks, wet margin.
- `crates/water_beds/src/stones.rs` — three stone classes, faceted shading, cast shadows, moss.
- `crates/water_beds/src/sprites.rs` — pixel-sprite primitives shared by the detail layers.
- `crates/water_beds/src/details.rs` — per-kind hero/detail layers and depth windows.
- `crates/water_beds/src/pixel.rs` — per-kind dispatch and depth tone stepping.
- `crates/water_beds/src/tests.rs` — determinism, seams, palette purity, signature coverage,
  depth response, art-rule checks; ignored diagnostics for coverage, timing and PPM dumps.
- `src/bin/water_beds_preview.rs` — static preview kit.

## 4. Choosing a bed in the game

Existing water scenes (`src/water.rs` / `src/water_pixel.wesl` own their current bed art; this
crate is the shared art layer for the terrain water milestone and future re-skins):

| Water scene | Bed kind(s) |
|---|---|
| Cenote Lagoon | `CenoteFloor` |
| Emerald Gorge River | `Riverbed` (calm bends may blend `Creekbed`) |
| Sunlit Cove Beach | `BeachShore` at the swash; `OceanSeabed` from the surf line outward; `TidePoolBed` in the tide pool |
| Stillwater Pond | `PondFloor` |
| Gloamfen Swamp | `SwampBed` in open water, `MarshBed` on reed flats |
| Open Ocean | `OceanSeabed` |

Terrain biomes (`crates/terrain_smooth` / `crates/terrain_engine`):

| Biome | Suggested beds |
|---|---|
| Emerald Meadow | `PondFloor`, `Creekbed` |
| Autumn Woodland | `Creekbed`, `PondFloor` |
| Boreal Taiga | `TarnBed`, `MarshBed`, `FrozenLakeBed` (winter) |
| Snowy Alpine | `TarnBed`, `FrozenLakeBed` |
| Gloamfen Marsh | `SwampBed`, `MarshBed` |
| Sunlit Savanna | `PondFloor`, `Creekbed` |
| Sunbaked Desert | `OasisBed` |
| Rainforest | `CenoteFloor`, `Riverbed` |
| Highland Rock | `PlungePoolBed`, `TarnBed`, `HotSpringBed` |

Integration pattern: the terrain/water body computes world `(x, y)` and a `depth` per pixel
(e.g. `clamp((water_level - bed_height) / max_depth)`), queries `pixel(seed, kind, x, y, depth)`
under its own depth-aware water pass, and keeps water tints/refraction/foam in that pass.

## 5. Preview kit

```bash
cargo run --release --bin water_beds_preview -- \
  --seed 7 --out-dir target/water_beds_previews --scale 3
```

Writes (default `--scale 3`; nearest-neighbour only; deterministic):

- `water_beds_sheet.png` + `_3x.png` — 4×4 contact sheet: title cell, 14 world-anchored crops
  (240×168 at depth 0.26), legend.
- `tiles/<slug>.png` + `<slug>_3x.png` — 256×256 crops per kind at depth 0.26.
- `water_beds_depth_strips.png` + `_3x.png` — one row per kind; depth 0.0 → 0.9 strip.
- `water_beds_seeds.png` — 14 kinds × seeds 7 / 42 / 1337.
- `water_beds_chunks.png` + `_3x.png` — 512×512 Riverbed and BeachShore panels each composed
  from four independent 256×256 `paint_rect` calls (seam proof).
- `dioramas/<slug>.png` (480×270) + `<slug>_3x.png` (1440×810) for all 14 kinds, and
  `water_beds_dioramas.png` (2×7 sheet) — in-water previews. The translucent depth tint in
  these dioramas is **preview-only**: binary-side `mix(bed, water, t)` with
  `t = (0.07 + 0.47·clamp(depth·1.6)^1.1)·smoothstep(0, 0.055, depth)` — capped at 54 % water
  so the bed stays readable, and eased in through the first few hundredths of depth so a
  shoreline cools into the water instead of showing a hard tint band. The game uses its own
  water shader.

The preview kit prints per-frame paint timings and verifies the seam composition (0 mismatching
pixels expected).

## 6. Verification

- **Tests** — `cargo test -p water_beds --release`: **13 passed, 0 failed**, 4 ignored
  diagnostics (`coverage_report`, `bench_frames`, `pixel_bench`, `write_previews`).
  `cargo clippy -p water_beds --release -- -D warnings` (and `--all-targets`) clean;
  `cargo build -p water_beds --release` ok (std only, no dependencies). Covered:
  determinism (incl. negative + fractional coordinates), `paint_rect` repeat / pixel
  agreement, chunk stitching at 0 / negative / odd origins with variable depth, palette purity
  (all 14 kinds × 5 depths × 96², opaque), distinct well-formed palettes (38 unique colours
  each, monotonic ramps, umber outlines), seed variation (> 8 % pixels), signature role
  coverage, render variety, depth response (darker + details disappear), HotSpring / Frozen
  art rules, Beach damp margin, calm showroom mix (near-white ≤ 6 %, detail clustering) and
  quiet wet-margin checks.
- **Preview run** — `cargo run --release --bin water_beds_preview -- --seed 7 --scale 3`
  writes **64 PNGs, ~9.4 MiB in ~1.7–1.9 s** (sheet 1062×880 + 3186×2640, depth strips
  556×424 + 1668×1272, seeds 576×1400, chunks 1092×596 + 3276×1788, 14 tiles 256²/768², 14
  dioramas 480×270/1440×810, diorama sheet 1008×2113). Two consecutive runs produced
  **64/64 byte-identical files** (sha256). Seam check: **0 / 262,144** pixels differ from a
  single 512×512 `paint_rect` call, for both Riverbed and BeachShore panels.
- **Timing** (release, `bench_frames` diagnostic, min of 7×12 frames, one core, shared
  machine under other-lane load — treat as a range): one 480×270 frame at depth 0.25 =
  **12.7–32.6 ms** per kind (HotSpring 12.7, Frozen 15.7, Beach 19.9, Marsh 20.2 … Pond 32.6);
  at depth 0.85 = **5.8–12.9 ms**. Per pixel ≈ 130–310 ns. A quiet preview run averaged
  **15.8 ms** bed paint per 480×270 diorama. A 256×256 chunk therefore costs roughly
  6–16 ms — fine for world/chunk baking, not yet a live per-frame field.
- **Visual review** — sheet at 1× and 3×, all 14 full tiles, depth strips, seed sheet, chunk
  seams and all 14 dioramas inspected at 1× (plus 3× crops for detail). Two independent art
  review passes drove the calm/clustered rewrite, palette restyle, Beach damp-margin fix,
  travertine terrace rebuild, magenta pale-tipped tide-pool anemones and marsh cattails.

## 7. Known limits

- Not yet wired into live game scenes or terrain water bodies: no terrain hydrology, water
  surface overlay, traversal or shader absorption uses the crate yet. Beds are the art layer
  only; depth is supplied by the caller.
- Painter cost: 12.7–32.6 ms per 480×270 frame at showroom depth (5.8–12.9 ms deep), roughly
  6–16 ms per 256² chunk — fine for static/chunk baking; not a live per-frame per-pixel field
  yet.
- Diorama depth fields and water tint are preview-only approximations, not in-game hydrology.
- No saving/edits; bed seed is the world seed (no per-basin override yet).

## 8. Provenance

All bed pixels are original, code-authored art in the style of the **Pixel Crawler Free Pack**
(Anokolisa, `assets/Pixel Crawler - Free Pack/`); no pack pixels are copied or embedded by this
crate. The pack's palette discipline (saturated classic 16-bit, warm-umber contours, faceted
planes) and `docs/art-direction.md` govern the look. Preview diorama tint is numeric, not
sampled.
