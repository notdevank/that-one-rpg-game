# Sunbaked Desert Sand Physics

Procedural dunes, a live 1 px sand heightfield, shaped boot prints and wind-blown sand
particles for the Sunbaked Desert biome. The simulation core is std-only Rust in
`crates/terrain_engine/src/sand.rs`; the Bevy overlay adapter is
`src/terrain/sand.rs`. Everything is deterministic from the world seed and uses no
third-party art, textures or physics crates.

## Run & review

```bash
# Boot the terrain showcase directly on the seed's Sunbaked Desert sample chunk
cargo run --release --bin desert

# Static previews (no game window)
cargo run --release --bin sand_preview -- --seed 7 --out-dir target/sand_previews

# Core sand tests (seed sweep, conservation, avalanche, prints, particles, parity)
cargo test -p terrain_engine --release --lib sand::tests -- --nocapture

# Bevy adapter tests (layout, grain targets, headless walking/landing/reset)
cargo test --release --lib terrain::sand -- --nocapture
```

`sand_preview` writes five deterministic PNGs:

| File | Content |
|---|---|
| `sand_dunes_seeds.png` | 2×2 sheet of procedural dune fields for seeds 7 / 42 / 1337 / 2025 (2×) |
| `sand_showcase.png` | Full sandbox with a sinuous boot-print trail, player, wind grains (3×) |
| `sand_footprints.png` | One print aging at 0 / 2 / 5 / 10 s, 4× close-up |
| `sand_wind_frames.png` | Three frames 0.2 s apart showing saltating wind grains and streamers (3×) |
| `sand_in_world.png` | Real terrain chunks + baked neighbour biomes + props + live sand overlay (2×) |

Controls in `desert` / `terrain` are unchanged: **WASD/Arrows** walk, **Shift** sprint,
**Space** hop, **N** next seed, **B** next biome, **H** hide HUD. The HUD gains a third
line while desert sand is live: wind %, grain count (wind / kicked) and live footprint
count.

## Procedural dune field

- `DuneField::new(world_seed)` derives independent field seeds, a wind direction
  **10°–42° south of east**, primary wavelength **136–182 px**, secondary dunelet
  wavelength (36–46% of primary), warp amplitude, bow amplitude and windward/lee split
  (0.70–0.80) from SplitMix64. Different seeds therefore produce visibly different
  crest direction, spacing and curvature.
- `DuneField::height(x, y)` is a pure world-pixel function built from four gradient-noise
  lookups (plus one 1D value noise for the swell). A sinusoidal cross-wind bow and
  Perlin warps curve the crests. The primary profile is an asymmetric dune: a convex
  windward rise to a sharp crest (`t^1.32`) and a steeper concave slip face
  (`(1 - t)^1.65`). Smooth interdune gaps and amplitude lobes break up the pattern;
  smaller dunelets (2–3 px) add bands inside the windward faces.
- **Shared base lattice:** `DuneBase` caches the field every 2 px on a world-aligned
  anchor grid and bilinearly interpolates at pixel centres. The baked chunk painter and
  the live sim both seed from this same lattice, so baked desert ground and the live
  overlay match **pixel-for-pixel at rest** (32,821 interior pixels identical on the seed
  7 sample chunk).
- **Four-tone cel shading:** `dune_tone(height_px, dhdx, dhdy)` computes
  `v = dhdx + dhdy + 0.012·height` using a ±2 px central gradient (0.25 scale), so
  surfaces facing the top-left sun / crests lighten and lee slip faces darken. Thresholds
  `0.30 / 0.10 / -0.17` map to the Sunbaked Desert ground ramp:
  `[172,110,70]` deep slip shade → `[204,144,88]` → `[234,186,116]` → `[254,226,164]`
  crest highlight. The wide stencil and 2 px base lattice keep cel contours clean rather
  than dithering at lattice cells.
- **Baked integration:** `paint.rs::build_dune_tones` shades Sunbaked Desert ground
  pixels; biome border tongues, cliff/ramp cells, ledge rims and cool shadow bands are
  painted afterwards exactly as before. `terrain_preview` and normal chunk streaming
  therefore show dunes even where the live overlay is not covering.

## Live sand heightfield

`SandSim` owns a world-aligned pixel grid covering the camera view plus a 56 px margin
(the 480×270 virtual view becomes about 608×384 px, snapped outward to 16 px cells). Only
Sunbaked Desert `Ground` cells are in the sand mask; cliffs, ramps and other biomes are
not simulated. A `draw` mask excludes the 1–6 px fringe strips that carry baked ledge
lips, shadows, cliff contacts and biome-border tongues, so the overlay never paints over
them.

Each fixed **1/15 s** tick runs:

1. **Wind transport** — every sand cell samples the height 5 px upwind. Positive
   exposure (`h − h_upwind > 0.03 px`) lifts sand at a rate proportional to the slope and
   the slowly varying wind strength (`0.50–1.0`) and deposits it 7 px downwind through
   bilinear weights, sand-only. The lift is multiplied by the fraction of deposit weight
   that lands on sand, so edges never lose or pile sand. Flat sand and lee faces do not
   erode, so dunes migrate/reshape rather than dissolve.
2. **Compaction creep** — compacted/disturbed cells relax toward the mean of their
   sand neighbours (conserving sand). This fills footprint bowls gradually while the wind
   can still deposit or erode over them.
3. **Avalanche relaxation** — four pairwise 8-neighbour passes move over-steep sand
   downslope in both directions at 12% of the excess above the angle of repose
   **1.30 px height per px run**. This sharpens slip faces and keeps piles stable.
4. **Compaction decay** — footprint compaction fades exponentially
   (`0.10 / s`); a footprint's tracking lifetime is 20 s with at most 96 live prints
   (oldest recycled first).

Adjacent mask cells are compiled into `active` index list + six precomputed neighbour
indices (`left/right/up/down/down-right/down-left`) whenever the mask changes, so each
tick only touches sand cells. When the camera moves near the edge of the sim rectangle,
`recenter` switches to a new world-aligned grid and copies live height + compaction in
the overlap; new cells seed from `DuneBase`. Seed/biome teleports (`N` / `B`) request a
fresh sim at the teleport target.

## Footprints

- Every stride on sunlit desert ground stamps a shaped boot along actual movement:
  **heel ellipse + ball ellipse + narrower arch**, 11×5 px. Walk stride 8.6 px
  (strength 1.0, ~1.50 px deep), sprint stride 6.8 px (strength 1.35, ~1.70 px deep);
  sides alternate left/right each step.
- A hop or fall landing stamps **both feet** at ±3 px with strength 1.65 (~1.86 px) and
  emits a ring of 9 kicked grains. Walking off sand or entering the air clears the
  stride accumulator.
- **Rim displacement:** 42% of the carved pixel-volume is redistributed as a soft raised
  rim around the print (ring weights `1.38 → 2.18`). The remaining 58% is compaction.
  Floors clamp each pixel to `base − 3.4 px` so repeated stamps cannot dig through the
  dune.
- **Compaction shading:** the print core sets compaction up to 0.92, darkening its dune
  tone to the deep slip shade while fresh, then to the shadow tone; as compaction decays
  the print settles back to ordinary sand shading over ~15–20 s. The dune height dent
  refills by granular creep and wind (control-twin test: 1.50 → 1.03 px at 2 s,
  0.95 px at 18 s; compaction 0.92 → 0.15).
- **Kick grains:** each walking print kicks 1–2 short-lived one-shot grains backward /
  outward from the heel (usually 2 for a normal stride, 3 when sprinting);
  sprinting prints are deeper and more frequent.
- One self-contained stamp reports removed sand, deposited rim volume, touched cells and
  max depth (`FootprintStamp`) for tests and tooling.

## Wind-blown sand particles

- `SandParticles` is a deterministic SplitMix64 pool seeded from the world seed, capped
  at **260 grains**; ambient wind target is **190** for a full desert view and scales with
  visible sand area (`sand_px / 340`). The sim's runtime HUD reports wind vs kicked
  grains separately.
- Ambient grains spawn at random sand points with a bias toward **aeolian streamers**:
  a slow cross-wind sine lane pattern (`wavelength 13.5 px` equivalent phase, drifting
  with time) accepts more grains in ribbons than between them.
- Each grain has world position, height `z`, velocity, drag toward wind speed (44–92 px/s
  scaled by wind), gravity 84 px/s², surface collision against the live heightfield, and
  restitution: ambient grains bounce with 34% vertical restitution + small hop and keep
  saltating until their 2.0–5.2 s lifetime ends, then recycle in place so the wind pool
  stays full. Out-of-bounds grains recycle.
- One-shot kicked grains have 0.55–1.15 s lifetimes and up to two low bounces; when the
  pool is full, the oldest kick grain is dropped before any ambient wind grain. Landing
  kicks form a radial ring; footstep kicks throw grains backward/outward from each heel.
- Grains render into the same overlay texture as **1 px pixels or 2 px wide clumps**
  (22% ambient), shaded from a three-colour grain palette
  (`[255,248,214]` glint / `[242,204,134]` warm / `[160,100,60]` shadowed) and projected
  up by their live height above the sand surface. Like the dunes, they are crisp nearest-
  filtered pixels drawn under props and the explorer.

## Rendering & runtime integration

- `render_sand_overlay(&SandSim, Option<&SandParticles>)` returns an RGBA texture. On
  `draw` pixels it shades the live heightfield with the same ±2 px gradient +
  `dune_tone_compacted` rule as the baked painter; transparent elsewhere. Airborne grains
  overwrite pixels where the underlying cell is sand.
- `src/terrain/sand.rs` (`SandPhysics`) boots one overlay sprite at world z = 0.5 (above
  chunks at z = 0, below y-sorted props/explorer at z ≥ 2.2) and a canvas texture sized to
  the current layout. `update_sand_physics` runs after `TerrainSet::Stream` and before
  `TerrainSet::Sync`, so it sees the frame's explorer/camera move and finishes before
  sprite z-sorting.
- The overlay is re-rendered/uploaded at most once per frame when the sim stepped (or on
  layout/reset changes). When no desert cell is in the sim rectangle the sprite is
  hidden and the physics is skipped. Resizing the window changes the layout; new image
  dimensions replace the old canvas and free the old texture.
- `TerrainPlugin` wires the system; `StartBiome(Biome::SunbakedDesert)` makes the
  dedicated `desert` binary boot at the seed's desert sample chunk. `TerrainWorld`,
  `Explorer`, `CameraRig`, chunk streaming and controls keep their existing behaviour.

## Verification record (release, last run)

- `cargo test -p terrain_engine --release --lib sand::tests`: **8 passed**.
  - 200-seed sweep: **200 distinct** dune fields, **191 distinct** wind signatures,
    relief 13.0–17.5 px (max height 18.3 px), all four tone classes sampled
    (`[196, 301, 418, 285]` hits over 6 probes × 200 seeds).
  - 32 s transport/avalanche run: total sand 24,333.2 → 24,333.3 (Δ +0.037 px·cells
    float drift), max slope **1.31** vs repose 1.30, height range 1.11–10.80 px,
    average change 0.58 px; deterministic twin bit-identical.
  - Over-steep pile: peak 27 → 6.83 px, max slope 1.02, mass conserved.
  - Footprint: 43.9 px·cells carved (42% = 18.5 px·cells pushed to the rim), 55 cells
    touched; dent vs unstamped control 1.50 → 1.03 px at 2 s and 0.95 px at 18 s;
    compaction 0.92 → 0.15; TTL expiry and 96-print recycle cap verified.
  - Particles: 48-grain pool stays full and deterministic over 6 s; bounce observed; air
    range 0–17.9 px; 7+ one-shot kicks accepted; hard cap 260 never exceeded and kicks
    never evict ambient grains.
  - Recenter: height 0.65 px and compaction 0.92 survive a 16 px shift, 34,560 sand px
    preserved, physics still conserves sand.
  - Baked/live parity: 32,821 overlay interior pixels byte-identical to the painted
    chunk on seed 7's desert sample chunk.
- `cargo test --release --lib terrain::sand`: **4 passed**, including a headless Bevy app
  running the real `update_sand_physics` system: 45 walk frames → 7 footprints, 194
  grains, 2.67 s sim time; hop landing kicks grains and adds prints; reset re-seeds and
  clears prints.
- `cargo test -p terrain_engine --release`: **18 unit + 15 contract tests passed**;
  chunk bake timing (12 chunks × 3 seeds) generate median 0.53 ms, paint median 3.01 ms,
  build median 3.06 ms / max 6.29 ms.
- Workspace (release, last full run): **109 root + 18 terrain unit + 15 contract tests
  passed, 0 failed**.
- Preview images checked at 2×/3×/4×: `target/sand_previews/sand_{dunes_seeds,showcase,
  footprints,wind_frames,in_world}.png`.

## Known limits / next

- Sand lives only on Sunbaked Desert `Ground` cells. Cliffs, ramps and other biomes show
  baked art only; footprints do not cross the 1–6 px baked-detail fringe strips at cell
  boundaries (this keeps crisp ledge rims/shadows and biome tongues).
- No persistent world edits: heightfield and prints survive camera recenter during play,
  but are re-seeded from the procedural field on seed/biome teleports, and nothing is
  saved to disk. No wind erosion of cliffs or rocks, no water/desert interaction yet.
- Wind direction is fixed per seed (10°–42° south of east); gusts vary strength only.
  Dunes migrate slowly (avg ~0.58 px change over 32 s) and are pinned to the procedural
  base outside the 56 px-margin live window by the baked chunk painter.
- No GUI playtest was run (project rule: user gives visual feedback after playing).
  Verification is unit tests, a headless Bevy system test and static 1×/2×/3×/4× previews;
  tuning of gust pacing and print lifetime should follow a real play pass.
