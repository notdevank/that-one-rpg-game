# tools/rock_import — imported rock atlas builder (Klyssilla + curated Yavuz CC0)

Two external packs are normalised into the game's R3 rock look with the project's own ramps
(`tools/rock_gen/r3_palettes.py`) using the **calm value-band recipe** (two earlier passes read too bold, then too flat/2D): source
stone tones keep their order, are rescaled into the 20th–90th percentile interior luminance band
of the biome's own R3 rocks and snapped to the nearest R3 ramp tone (3–5 flat tones that keep dark
front/base faces and lit tops → readable 3/4 volume, no hi slabs/black pits), the source's own
silhouette rim is recoloured in place to a softened warm-umber outline (mix 0.38 toward the deep
tone; no extra ring → a single 1 px line), and the R3 three-step contact shadow band is appended
(`RGB 12,18,28`, alpha 122/78/42, 4 rows, `base_offset_y = 4`). Gem ramps (ice, amethyst) and
accent ramps (moss, snow, lava, gold, ore) keep their full mapping. **Only medium/large rocks are
imported** — pebbles, shore stones and small riffle stones stay the project's own R3 / procedural
art (the packs' tiny 5–18 px bits read as flat 2D tiles in the 3/4 world).
The raw packs are read from `/home/devank/Downloads` (never copied into the repo) and every
output is deterministic.

## Build (committed outputs)

```bash
python3 tools/rock_import/build_imported_library.py          # default --src-dir /home/devank/Downloads
python3 tools/rock_import/build_imported_library.py --src-dir /path/to/downloads
```

Writes:

| path | what |
| --- | --- |
| `assets/rocks/imported_atlas.png` | shelf atlas (1024×780, ~163 KB, 188 sprites, 2 px padding, dims % 4 == 0) |
| `assets/rocks/imported_manifest.json` | provenance, licences, QA, entries, scatter table |
| `src/terrain/rock_import_data.rs` | generated Rust constants + `IMPORTED_ROCK_ENTRIES` + `IMPORTED_SCATTER` |
| `target/rock_previews/rocks_import_biome_scatter_2x.png` | per-biome imported scatter board |
| `target/rock_previews/rocks_import_water_2x.png` | per-scene in-water rocks + shore stones board |

## What is in the atlas (188 sprites)

* **Biome land sets** (9 biomes): Klyssilla land pieces per biome — small pair (`v3`, `v14`) and
  cluster (`v10`), boulder piles (`v5`, `v17`) — plus curated Yavuz cells: two 1:1 boulders
  (`v13`, `v19`), 50 %-smart-downsampled outcrop (`v12`) and a 1:1 giant formation (`v18`, in
  BorealTaiga, SnowyAlpine, SunbakedDesert and HighlandRock). Pebble slots stay R3.
  The old R3 round smooth/eroded boulder, small and pebble slots (`v14`, `v17`, `v19`, `v15`)
  are replaced by these imported rocks / faceted R3 pebbles (see `rock_atlas::rock_sprite_for`).
* **Water bank** per water scene (`Beach`, `Pond`, `Cenote`, `River`, `Swamp`): Klyssilla
  clusters and B-layout ledges (≥ 24 px wide) with the cyan rim stripped for in-water rocks
  (`water_cluster`, `water_big`); small riffle stones and all shore stones stay procedural.
  The existing `smooth_terrain::world_life::submerge_water_rock` draws the waterline cut, tinted
  submerged rows and broken foam collar in the game's water palette.
* **Coastal pool** (18 Klyssilla ledge/cluster/stone sprites in `COASTAL_*` ramps) mixed into
  `rock_atlas::coastal_rock_sprite`.
* **Special pool** (16 Yavuz ore/lava/amethyst/ice/marble/purple/obsidian formations) mixed
  into `rock_atlas::special_rock_sprite`.

Runtime lookup lives in `src/terrain/rock_import.rs`; `rock_atlas::rock_sprite_for` consults
`scatter_override` before the R3 pool, and `world_life.rs` consults the water bank (clusters /
ledges only) before the procedural composer; pebble scatter, shore stones and small riffle
stones stay project art. The R3 size-class / solidity tables stay authoritative.

## Research pilot (unchanged)

`normalize_pilot.py` is the original research-only proof (boards `rocks_*_map.png`,
`rocks_style_match_*.png`); see `docs/rocks-research.md` §5. `build_imported_library.py` imports
its palette/shadow helpers.

Licences: Klyssilla — personal/commercial use allowed, modify OK, credit optional, no
resale/repackage/redistribution; Yavuz — CC0. See `assets/rocks/imported_manifest.json` and
`docs/art-direction.md` provenance.
