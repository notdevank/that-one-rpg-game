# R3 Rock / Boulder / Giant Formation generator

Project-owned, 100 % procedural 16-bit pixel-art rock library for the 3/4 top-down
Rust/Bevy fantasy RPG. Nothing is sampled, traced or recoloured from third-party packs;
the Pixel Crawler rocks are used only as a visual craft reference in the pilot sheet.

## Rebuild

```bash
python3 tools/rock_gen/build_rock_library.py                 # sprites + atlas + manifest + Rust data + previews
python3 tools/rock_gen/build_rock_library.py --determinism   # + rebuild into a temp dir and compare SHA-256 of every output
python3 tools/rock_gen/build_rock_library.py --no-previews   # assets + Rust data only
```

Requires Python 3 with Pillow + numpy, and the Flatpak ArtCraft `photocraft-cli`
(used for the lossless atlas pass; verified byte-identical afterwards).

## Outputs

| path | what |
| --- | --- |
| `assets/rocks/rocks/<short>/<id>.png` | 225 biome rocks (9 biomes × 25: 20 faceted + 5 smooth/eroded) |
| `assets/rocks/coastal/<id>.png` | 23 Coastal shore rocks (18 faceted + 5 smooth) |
| `assets/rocks/special/<id>.png` | 18 Special ores / crystals / landmarks |
| `assets/rocks/rock_atlas.png` | 2px-padded shelf atlas, dims multiple of 4, 1020×1000 (222.1 KB) |
| `assets/rocks/manifest.json` | schema_version 1 metadata + QA summary |
| `src/terrain/rock_data.rs` | generated atlas constants + `ROCK_ENTRIES` |
| `src/terrain/rock_atlas.rs` | hand-written loader / lookup module |
| `target/rock_previews/r1_pilot_4x.png` | PC reference + 17 originals (incl. 4 smooth) at 4× |
| `target/rock_previews/r1_all_biomes_1x.png` | 9 biome rows × 25 rocks, sorted pebble → giant |
| `target/rock_previews/r1_coastal_special_2x.png` | 23 Coastal + 18 Special at 2× |
| `target/rock_previews/r1_giants_2x.png` | all giant formations + spires at 2× |
| `target/rock_previews/r1_smooth_rocks_2x.png` | 50 smooth / eroded pebbles, cobbles, boulders & whalebacks at 2× |
| `target/rock_previews/r31_pilot_compare_2x.png` | side-by-side R2 old vs R3 pilot comparison at 2× |

## R3 Pipeline (Active)

1. `r3_palettes.py` — **Rich hue-shifted 6-tone stone ramps** (`crevice`, `deep`, `shadow`,
   `mid`, `lit`, `hi`) calibrated to sit harmoniously on the game ground alongside V5.2 flora
   (warm sunlit ochre/ivory tops → cool slate/umber/indigo deep shadows) plus unified
   warm-umber-leaning 1px outlines (`#281c0d` family).
2. `r3_engine.py` — **Sculpted Crisp-Facet 16-bit Pixel-Art Engine**:
   * Chiseled asymmetrical polygonal silhouettes rooted flat into the ground (no ovals,
     no stacked toy blocks, no stray 1px floating debris).
   * Crisp planar faceting via diagonally-skewed 3D cleavage-plane cells: bold flat-shaded
     planes (`tone 4` sunlit top shelf, `tone 3` primary mid body, `tone 2` front bevel,
     `tone 1/0` deep shadow flank) with sparse broken 2–5px ridge catchlights (`tone 5`)
     and selective darker step creases where planes drop starkly.
   * Clean cel-shaded smooth/water-worn river stone mode with silky curved bands and an
     upper-left specular arc (zero Y-cracks).
   * Organic scalloped moss/snow/leaf/lichen cushions with 1px cast shadow lips; biome-specific
     grounded foot dressing; coastal wet intertidal bands, barnacles, kelp, and tidepools.
   * Bespoke radial translucent hexagonal crystal spears, connected recessed metallic ore
     veins/pockets, sharp flat-topped hexagonal basalt colonnades, carved glowing runestones,
     and sweeping monolithic natural stone arches.
   * Tight 1px warm-umber-leaning outline + soft 3-stepped contact shadow band (`RGB 12,18,28`).
3. `r3_builder.py` — Maps all 266 catalog entries (`r1_entries.py`) to R3 compositions.
4. `build_rock_library.py` — Runs strict QA gate (266/266), packs shelf atlas, runs lossless
   `photocraft-cli` check, writes `manifest.json` + `src/terrain/rock_data.rs`, renders previews.

(Legacy R1/R2 modules `palettes_r1.py`, `r1_engine.py`, `r1_formations.py`, `r1_roster.py`
remain for reference and catalog metadata compatibility via `r1_entries.py`.) target sizes, recipes).
6. `build_rock_library.py` — synthesis, QA gate, atlas pack, photocraft lossless pass,
   manifest, `rock_data.rs`, preview sheets, determinism check.

## Art direction (R2)

R1 built rocks from convex solids and random hulls: at sprite scale they read as
low-poly gems, boxes or stacked pancakes, with flat pale planes, white 1px wireframe
bevels, heavy near-black cut-out outlines and ribbon-like caps.  The R2 pass rebuilt the
renderer around rules taken from pixel-art rock tutorials and the game's own terrain art:

* **Silhouette first, lumpy and flat-bottomed.** A good rock is a couple of big angular
  lumps, not a ball or a cube.  R2 masses are prism-like: irregular base ring, inward
  top ring, tilted peaking crown, clamped flat foot.  A sun-side peak with a shoulder
  dropping away is the default.
* **A few big flat planes, each one shade.** The references agree that faces — not round
  shading — make stone read as stone, and that the darkest shade must be really dark.
  R2 uses five stone shades per ramp (deep / shadow / mid / hi / brightest) under a high
  top-left sun; each plane is one flat tone.  Plane borders get a **darker** 1px crease
  (Pixor: "a line a shade darker than the stone around it"), not a bright wire.
* **Highlights are few, flat patches.** Broken segments along the sun-facing rim plus
  small flat flecks; never a continuous rim-light or glossy bevel.
* **Hand-cut detail, not noise.** Angular chipped silhouette corners, 2–4px facet flakes,
  small dark pockmarks with a single lit pixel on their lower-right, hairline cracks with
  one lit lip pixel.  Detail density scales with sprite area.
* **Outlines tinted and reduced.** Outline colour is the ramp's deep tone darkened (hue
  matched, never black), 1px around with one extra pixel below / right for weight;
  interior overlaps are deep creases.  Mirrors how terrain cliffs use dark seams and
  bright sod lips rather than sticker borders.
* **Moss / snow have their own light.** Caps drape most (not all) of the crown, cluster
  hi / mid / shadow tones toward the sun side, hang drips and cast a deep under-lip line.
* **Smooth means water-worn, not egg.** Rounded superellipsoid masses (chunky exponents,
  low-frequency lumps, leaning crown, flat foot) with the same five flat value bands and
  the same chip / flake / pockmark / crack language as the crags.

Reference reading (study only — no pixels copied):

* Pixor — *How to draw pixel art rocks*: <https://pixor.art/learn/pixel-art-rocks>
* SLYNYRD — *Pixelblog 13 – Rocks*: <https://www.slynyrd.com/blog/2019/1/22/pixelblog-13-rocks>
* SLYNYRD — *Pixelblog 21 – Top Down Objects*: <https://www.slynyrd.com/blog/2019/9/18/pixelblog-21-top-down-objects>
* Pixel Crawler Free Pack `Environment/Props/Static/Rocks.png` (in-repo visual reference, study only)

## QA gate (all enforced in the build)

* art alpha strictly `0` or `255`; partial alpha only RGB `(12, 18, 28)` (zero halos)
* `base_offset_y >= 2`; contact row non-empty; nothing opaque inside the shadow band
* every sprite inside its size-class window; tight crop (opaque art spans full width)
* moss / snow / lichen / leaf / dust dressing only on upward-facing planes (top faces, ledges, column tops) or tucked at the foot; never floating on vertical cliff faces
* 266 unique pixel buffers (SHA-256)
* atlas byte-identical to the packed sprites after the `photocraft-cli` pass; 2px padding
* two independent runs produce identical SHA-256 for every output (sprites, atlas,
  manifest, `rock_data.rs`, previews)

## Roster (266 sprites)

* 9 biomes × 25 = 225 (20 faceted + 5 smooth / eroded) + Coastal 23 + Special 18.
* Size classes: pebble 49, small 49, boulder 64, outcrop 36, spire 25, giant 43.
* Smooth / eroded family (50): `rock_<biome>_pebble_smooth`, `..._small_smooth`,
  `..._boulder_smooth`, `..._boulder_eroded`, `..._giant_whaleback`; Coastal's eroded
  slot is `..._boulder_tideworn`.  They are mixed into the normal `rock_sprite_for`
  scatter pools; `rock_atlas::smooth_rock_sprite_for` returns a smooth one directly.
* Per-biome archetypes are unchanged from R1.1: hero boulders (dome / slab / escarpment /
  twin-peak / bluff / boss / butte), tor & kopje piles (classic / perched / double-crown /
  lean / kopje / stepped / karst-tor / cube-tor), standing stones (broad / slab / stepped /
  shard / leaning / notched / crag / diagonal), natural arches with a curved ring of
  leaning voussoirs and an open vault, tiered ledge outcrops, split boulders with a dark
  cleft and wedge rubble, six distinct ore-host silhouettes.

## Generator notes (R2 changes)

* `make_solid` kinds `cube` / `dodeca` / `icosa` / `hull` / `prismN` / `pyrN` / `slab` /
  `spire` now build R2 masses (`Solid.style = "r2"`); `crystalN` keeps the legacy
  convex-gem path with bright bevel ridges.  `stamp_mass` dispatches on `Solid.style`
  and takes an `rng` (required for R2 detail passes).
* R2 masses fill their recipe box up to a 64× anisotropy cap, so existing piece
  placements keep working; silhouette shapes come from the generator, not box corners.
* Caps are partial-coverage and lumpy (`apply_cap` v2); stone ramps, caps and outlines
  are unchanged data.  Outline colour is computed at sprite finalisation as
  `darken(deep, 0.40)`; `finalize` adds the extra bottom / right outline pixel.

## Known nits

* Whaleback giants are the least characterful smooth form (large banded domes).
* Some stacked recipes (tor `perched`, spire `crag`, karst towers, tiered ledge piles)
  still read as boulder piles rather than one monolith — by design, but the most
  "stacked" of the set.
* Pockmarks and chips are subtle at 1× (obvious from 2× up).
