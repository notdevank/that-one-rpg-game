# Terrain Engine — Web Research Notes (2026-12-26)

Scope: research done before building our own procedural terrain engine for the 3/4 top-down
pixel-art RPG in Bevy 0.20. Goal: seeded streaming chunks past one screen, several biome
palettes, terraced elevation with climbable ramps / stairs and drop-down ledges.

## Sources consulted

- Red Blob Games — [Making maps with noise functions](https://www.redblobgames.com/maps/terrain-from-noise/) (Amit Patel, 2015, last updated 2026)
- Red Blob Games — [Procedural River Generation](https://www.redblobgames.com/maps/rivers) (working draft, 2025)
- Core Keeper Wiki — [World](https://corekeeper.atma.gg/en/World) (community wiki; chunk sizes, biome layout, generation order)
- [Core Keeper generator notes](https://github.com/depuschm/procedural-generation-guidelines/blob/main/examples/core-keeper/README.md) (curated compilation of Pugstorm patch notes / dev posts)
- Pugstorm — [KYORA development blog #02](https://chucklefish.org/blog/kyora-development-blog-02/) (Felix Westin, 2025; world generation at Pugstorm)
- 80.lv — [Noita: a Game Based on Falling Sand Simulation](https://80.lv/articles/noita-a-game-based-on-falling-sand-simulation/) (Nolla Games interview, 2019)
- Radical Fish Games — [CrossQuestion: Why do we use auto jump in CrossCode?](https://www.radicalfishgames.com/?p=1168) (2013)
- Radical Fish Games — [Movement Physics of CrossCode](https://www.radicalfishgames.com/?p=72) (2013)
- Radical Fish Games — [CrossCode Update #56](https://www.radicalfishgames.com/?p=2475) (height map editor for cliffs and rivers)
- Screen Rant — [Sea of Stars interview with Thierry Boulanger](https://screenrant.com/sea-stars-interview-thierry-boulanger) (2023)
- Game Developer — [Eastward's creators share insights on making pixel art adventures](https://www.gamedeveloper.com/art/eastward-s-creators-share-insights-on-making-pixel-art-adventures) (2021)
- pret/pokeemerald — [source](https://github.com/pret/pokeemerald) (`include/global.fieldmap.h`, `src/event_object_movement.c`)
- SLYNYRD — [Pixelblog 43 — Top Down Tiles Part 2](https://www.slynyrd.com/blog/2023/3/26/pixelblog-43-top-down-tiles-part-2) (2023)
- Tiled — [Using Infinite Maps](https://doc.mapeditor.org/en/stable/manual/using-infinite-maps/)
- StarArawn — [bevy_ecs_tilemap](https://github.com/StarArawn/bevy_ecs_tilemap) (crate 0.20.0 for Bevy 0.20, checked 2026-12-26)

## Findings

### Noise, elevation, climate and biomes

- The canonical quick recipe: layered gradient noise (fBm) for elevation, normalized octave sums,
  redistribution (`pow`) to push mid elevations into flat valleys, a **separate** noise field for
  moisture, and a lookup table that maps (elevation, moisture) to biomes (Whittaker-style).
  Temperature can come from latitude-like gradient plus altitude cooling. **Never reuse the same
  seed/offset for two fields** — they correlate and biomes line up in bands. Thresholds always
  need per-project tuning.
- Terraces are simply rounded elevation (`round(e * n) / n`). Ridged noise (`2*(0.5-|0.5-noise|)`)
  gives sharp mountain ridges. Domain warping bends shapes away from computery grids.
- Object scatter (trees/rocks) should use blue noise / Poisson disc / jittered grids; high-frequency
  noise maxima is a poor, clumpy substitute.
- Local `f(x, y)` fields are exactly what makes infinite/streaming maps possible (parallel,
  no global state) — but the author's own caveats: every place "feels the same", and local fields
  cannot produce global features such as a river from the highest peak to the sea.
- Core Keeper shows how shipped games add structure: biome areas are seed-rotated sectors at fixed
  distance ranges from the centre with wavy deterministic boundaries (not pure noise); the world is
  split into 64×64 tile chunks generated as the player approaches; terrain is fixed by the seed
  (smaller scenes/dungeons may differ). Its newer generator thresholds noise into per-pixel maps
  (tile type in R, biome in G, ore in A, flags in B) on the GPU and a second rule pass turns those
  pixels into world tiles. Lessons from their patch notes: reserve whole footprints for big
  structures before placing anything else, promise rare content by minimum count rather than
  chance, and note that 1.0 replaced endless worlds with limited ones to make exploration denser.
- Noita pairs authored Herringbone Wang-tile pieces (Sean Barrett) with randomized contents inside
  each piece to hide seams and control pacing; its 64×64 pixel simulation chunks use dirty rects.
  The takeaway is not to ship raw noise alone: mix deterministic macro structure with procedural
  detail.
- Rivers are the known hard part for infinite worlds. Flow accumulation (every cell drains to its
  lowest neighbour, tributaries merge) is global; the Red Blob rivers draft lists the infinite-map
  trade-offs: cap river length, allow rivers that don't always flow downhill, or place rivers
  first and carve elevation to match them. Not part of terrain v1.

### Elevation and traversal

- CrossCode keeps true 3D entity coordinates `(x, y ground, z height)` in a 2D game. Its designers
  chose auto-jump because "CrossCode is about height — not about jumping"; the only uses are jump
  up a platform, jump down a platform, jump over gaps, with a deliberately low jump height. They
  also warn that too many stacked heights make the 3D layout hard to read. A height-map editor
  let designers iterate cliffs/rivers quickly.
- Pokémon Emerald (Gen 3) stores a 4-bit elevation beside metatile + collision in every map cell
  (`MAPGRID_ELEVATION_MASK = 0xF000`). `ELEVATION_TRANSITION (0)` marks stairs — a walker may
  enter/leave any elevation through them; `ELEVATION_MULTI_LEVEL (15)` marks bridges — the walker
  keeps their height; otherwise an elevation mismatch blocks movement. Elevation also feeds sprite
  priority/subpriority tables. Proven, minimal model: cell elevation + transition cells + mismatch
  blocking.
- Sea of Stars leaned into "unshackled traversal": hoist up, jump down off everything, jump back
  down from any height; verticality is rare for this rendering/camera angle and dynamic lighting
  gives the height volume so players can read where to go.
- Eastward is "a 3D game with a 2D perspective" in a custom engine; assets are split into layers
  and rebuilt in 3D with hand-painted bump maps and shader lighting. The lead programmer's tip:
  elevation is your friend in 2D top-down, because it stops foreground elements from occluding
  elements behind them.
- Rendering lesson: 3/4 top-down only shows camera-facing (south) cliff walls. Our explicit face
  cells make walls occupy their own 16px grid rows, so the projection stays simple and no global
  row-shifting is needed. Higher ground immediately north of lower ground shows a wall; other
  directions read as ledges (bright rim on the high side, shadow on the low side, blocked climb,
  droppable).

### Pixel-art terrain craft

- Slynyrd's layered top-down tileset workflow: start the wall set with the front-facing wall
  texture, then make it connect to the angled sides, the wall top and the ground. Layered tiles
  with transparent backgrounds combine ground types without a combinatorial explosion. Drop
  shadows at the wall base integrate rock walls onto grass, dirt or sand. Sand reads best as long
  calligraphic clusters, not dense noise. Balancing tile connections is where most of the time
  goes — plan for iteration.
- This matches the house style already in `src/water.rs` scenes: flat 3–4 tone cel clusters, crisp
  1px dark rims, hue-shifted palettes (warm highlights, cool shadows), top-left light.

### Engine / ecosystem notes

- `bevy_ecs_tilemap` 0.20.0 (Oct 2026) targets Bevy 0.20 and is a solid ECS tile renderer, but it
  is tile/atlas-centric; our art is painted per pixel into per-chunk textures, so a dedicated
  chunk-texture path is simpler and fewer draw calls. It remains an option if we later add
  hand-authored tile assets.
- Tiled's infinite maps use sparse chunks internally — the same concept as our keyed chunk cache.
- Bevy already has everything needed for the adapter: nearest-filtered `Image`s, sprites, UI
  text, `Camera2d` projection, and (optionally) async task pools for background bakes.

## Decisions locked for the build

1. **Own engine crate** `crates/terrain_engine` (pure Rust, std only) + a Bevy adapter in the
   root crate; new `terrain` binary; the six water scenes stay untouched.
2. **Chunking**: 16px cells, 16×16 cells per chunk (256×256 px). Everything is a pure function of
   `(seed, world coords)`; signed chunk coordinates; deterministic chunk regeneration.
3. **Elevation model**: `raw_level ∈ 0..=3` (16px tier). South-facing cliff bands become explicit
   `Face` cells derived locally from the raw level field; whole face-band columns can be `Ramp`
   cells placed at deterministic world-space spacing along contours. Ramps must be frequent enough
   that a connectivity flood-fill over sampled windows finds no large unreachable regions.
4. **Traversal**: walk same-level ground; walk ramps/stairs up and down; walk off a higher ledge
   to drop to the ground below (no damage); blocked from climbing a cliff without a ramp; Space is
   a visual hop only. Logical z drives rules, not a global sprite lift — screen-y movement across
   the face/ramp sells height in this projection.
5. **Biomes**: nine climate-driven palettes (Emerald Meadow, Autumn Woodland, Boreal Taiga, Snowy
   Alpine, Gloamfen Marsh, Sunlit Savanna, Sunbaked Desert, Rainforest, Highland Rock), with an
   anisotropic macro field / large climate regions so the world has structure beyond local noise.
   No water bodies in v1.
6. **Art**: per-chunk pixel painter — broad cel clusters + sparse deterministic detail, organic
   stippled biome borders, south cliff faces with lip / strata / base contact shadow, readable
   biome-styled stairs, ledge rims, jittered deterministic props drawn as y-sorted sprites.
7. **Presentation**: 480×270 virtual grid, 960×540 default window (2×), nearest filtering,
   snapped following camera, streaming chunk cache, small explorer sprite (20×28), HUD with seed /
   biome / chunk / level, keys `N` new seed, `B` jump to next biome, `H` hide HUD.
8. **Verification**: headless cargo tests (determinism, field range, biome distribution, face/ramp
   validity, traversal rules, connectivity seed sweep, painter sanity), release chunk timing, and
   static PNG previews (`terrain_preview`) — no GUI playtests; the user gives visual feedback
   after playing.

## Deferred / open

- Lakes, rivers, shorelines and wiring the existing live water sim to terrain (view-window sim
  anchored to world-space depth) — later milestone; rivers need an explicit infinite-world
  trade-off.
- Points of interest, structures/dungeons, trails, biome anchors beyond climate fields.
- Full y-sorted occlusion for back-side hills (closed ridges' north edges are hidden by the
  projection; we bias elongated east-west plateaus so south-facing walls dominate).
- Jump-up low ledges, climb/hop traversal verbs, bridges/multi-level cells.
- Real-time sky/day-night pass, world-shader shadows/AO, night tint on terrain.
- Save/edits, finite-region option (Core Keeper's density trade-off), LOD/background chunk baking
  if synchronous baking shows hitches.
