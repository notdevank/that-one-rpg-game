# 09b — World prop art & player atlas for the Godot main world

Status: **built and verified** (2026-12-28). This is the art data layer for the smooth-terrain
main world (`--bin terrain` in Bevy: `src/smooth_terrain` + `crates/terrain_smooth`). It
gives Godot every prop sprite, atlas rect, anchor, collision footprint and tree/rock flag,
plus the player 8-dir atlas, **without** depending on the Bevy crates at runtime or on
`godot/tests/` (which is `.gdignore`d).

## TL;DR — what was added

| Path (owned) | What |
|---|---|
| `godot/tools/world_bake/` | Standalone Rust crate that bakes the manifest + copies atlases. No Bevy dependency. |
| `godot/assets/world/manifest.json` | 564,057 bytes, 1215 entries + tables (schema `pixel_water_sim.world_props/v1`). |
| `godot/assets/world/flora_atlas.png` | 4064×944, 1,017,155 bytes — byte-identical copy of `assets/flora/flora_atlas.png`. |
| `godot/assets/world/grass_atlas.png` | 512×88, 18,811 bytes — copy of `assets/grass/grass_atlas.png`. |
| `godot/assets/world/rock_atlas.png` | 1020×1000, 227,479 bytes — copy of `assets/rocks/rock_atlas.png`. |
| `godot/assets/world/imported_rock_atlas.png` | 1024×780, 167,250 bytes — copy of `assets/rocks/imported_atlas.png` (Klyssilla / Yavuz rock overrides). |
| `godot/assets/player/` | `atlas.png` (120×3328), `manifest.json`, `shadow_0..2.png` — copies of `godot/tests/golden/player/` goldens. |
| `godot/scripts/player_art.gd` | **not edited** — its candidate list already searches `res://assets/player` (see §7). |

`.import` files for the 8 new PNGs were generated with `godot --headless --path godot --import`
(default lossless 2D texture import; project default filter is nearest).

## 1. Where the prop art comes from (Bevy pipeline)

`PropArt::build` (`src/smooth_terrain/runtime.rs:782`) loops:

```
for biome in terrain_smooth::Biome::ALL        (9)
  for kind in terrain_smooth::PropKind::ALL    (14)
    for v in 0..kind.variant_count()           (12/12/12/12/12/12/12/8/20/6/4/6/3/4)
        art = prop_sprite(kind, v, biome)      (src/smooth_terrain/art.rs:54)
```

`prop_sprite` maps the smooth enums 1:1 onto the classic ones and calls
`src/terrain/art.rs::prop_sprite` (line 994), which routes:

1. `Rock` → `terrain::rock_atlas::rock_sprite_for` (`src/terrain/rock_atlas.rs:303`):
   imported Klyssilla/Yavuz scatter override (`rock_import::scatter_override`, 76
   `(biome, variant)` pairs in `IMPORTED_SCATTER`) → 20-slot `ROCK_SCATTER_SLOTS` mix over
   the R3 rock atlas (pebbles, small, boulders, outcrops, spire, giant) → smooth/eroded
   entries are replaced by the same class's faceted sprite → fallback chain.
2. `GrassTuft` → `grass_atlas::grass_sprite_for` (`src/terrain/grass_atlas.rs:74`);
   `variant % 6`. Every biome has a G1 grass sprite, so no GrassTuft falls through.
3. Everything else → `flora_atlas::flora_sprite_for` (`src/terrain/flora_atlas.rs:120`):
   exact `(biome, prop_kind)` pool first; if empty, a cross-biome fallback pool of every
   entry with that `prop_kind` (list order = `FLORA_ENTRIES` order; `Glowcap` pools are
   stable-sorted `glowcap_*` first, then by id); variant picks `pool[variant % len]`.
4. There is a procedural Pixel-Crawler pack fallback after that, but **it is never reached
   for the 9 smooth biomes** (verified: all 1215 entries resolve to one of the four atlases,
   no warnings).

Every atlas lookup is a **plain rect crop** of an embedded PNG (`crop()` copies rows
verbatim; `base_offset_y` comes from the metadata). No palette swap, resampling or trim is
applied on this path. That is why the unmodified atlas PNGs can be copied byte-identical
and only rects need to be emitted.

Consequences visible in the manifest (not bugs — they mirror the code):

* Cross-biome fallback: `GloamfenMarsh / SnowPine / v2` → `alpine_frost_birch`
  (flora atlas, 143×172); `SnowyAlpine` has no exact `SnowPine` pool either.
* `Glowcap` sort: e.g. `Rainforest / Glowcap / v0` → `glowcap_teal_cluster`.
* `Rock` overrides: `EmeraldMeadow / Rock / v17` → `imp_emeraldmeadow_pile_alt`
  (imported atlas); pebble slots (v1, v4, v8, v11, v15) and the spire slot (v16) stay R3.

## 2. The bake tool (`godot/tools/world_bake/`)

```
godot/tools/world_bake/
├── Cargo.toml / Cargo.lock / .gitignore     # own workspace; own target/ (96 MB)
├── README.md
├── src/lib.rs                               # module tree + stub player_art (only referenced by unused player wrappers)
├── src/terrain/mod.rs                       # #[path] includes: src/terrain/{art,flora_atlas,flora_data,grass_atlas,
│                                            #   grass_data,rock_atlas,rock_data,rock_import,rock_import_data}.rs
├── src/smooth_terrain/mod.rs                # #[path] includes: src/smooth_terrain/art.rs
├── src/main.rs                              # bake: enumerate -> resolve -> verify -> emit manifest + copy atlases
├── check_assets.gd                          # optional Godot 4.8 headless verifier (see §7)
└── target/release/world_bake                # 96 MB target dir (own disk; /tmp is small)
```

* Same trick as `godot/tools/ref_dump`: the Bevy files are included **unmodified** via
  `#[path]`; their `include_bytes!` still resolve relative to the original file, so the
  tool uses the exact atlas bytes the game compiles in. `src/player_art.rs` is stubbed
  because `smooth_terrain/art.rs` mentions it only in unused player wrappers. No Bevy in the
  dependency graph (only `image 0.25.10`, `sha2 0.11.3`, `terrain_engine`, `terrain_smooth`).
* The Bevy lookup functions return cropped pixels, not rects, so `main.rs` mirrors their
  selection (`resolve_flora`, `resolve_grass`, `resolve_rock`, `is_smooth_id`,
  `ordered_class_pool`, `scatter_meta`) over the now-`pub` generated data modules, then
  asserts the crop equals `prop_sprite()`'s `SpriteImage.pixels` **for every entry**. Any
  mismatch falls back to a pixel-hash search over all atlas entries and prints a warning; a
  real miss is a hard error.
* `prop_solid_footprints_for` / `rock_footprints` / `tree_canopy_split_y` and the constants
  (`ROCK_FOOT_BAND_ROWS=8`, `ROCK_FOOT_DEPTH=0.42`, `ROCK_FOOT_MIN_HALF_WIDTH=4.0`,
  `ROCK_BURY_MAX_FRACTION=0.22`, `ROCK_BURY_MAX_ROWS=16.0`) are copied from
  `src/smooth_terrain/runtime.rs` (that file is a Bevy adapter and cannot be `#[path]`-
  included). They are kept in sync by the doc/reference below; an independent
  re-implementation was used to cross-check the output (§8).
* Output is deterministic and byte-stable.

### Regenerate (exact commands, measured timings)

```bash
cd "/home/devank/Projects/that one rpg game/godot/tools/world_bake"
CARGO_TARGET_DIR="$PWD/target" cargo build --release --offline   # 29.4 s cold (32 crates, own target/)
./target/release/world_bake                                     # ~0.25–0.30 s; writes godot/assets/world/
./target/release/world_bake --check                             # ~0.25 s; exit 1 if output is stale, writes nothing
# optional: ./target/release/world_bake --out /some/dir
```

The crate's `target/` was used instead of `/tmp` (the README of `ref_dump` notes `/tmp` is
a small tmpfs on this machine). `--offline` relies on the local cargo cache (same crate
versions as `ref_dump`); drop it if the cache is cold.

Rebuild triggers automatically when the included Bevy sources or the embedded atlas PNGs
change (`#[path]` + `include_bytes!` are tracked by cargo). Before writing, the tool also
checks that the on-disk Bevy atlas bytes (`assets/flora/flora_atlas.png`, …) still equal
the embedded bytes and aborts with a "rebuild world_bake" message otherwise.

## 3. Manifest schema (`godot/assets/world/manifest.json`)

Top-level keys, in order: `schema`, `generator`, `source`, `anchor`, `atlases`, `biomes`,
`prop_kinds`, `grass`, `rock`, `counts`, `entries`. Godot's `JSON.parse_string` returns all
numbers as `float` — cast rect/footprint fields with `int()` / use them as floats.

### 3.1 `schema`, `generator`, `source`, `anchor`

* `schema`: `"pixel_water_sim.world_props/v1"`.
* `anchor`: human-readable anchor rules (same text as §5): `base_point`,
  `sprite_top_left`, `base_row`, `canopy_split_y`, `rect`.

### 3.2 `atlases[]`

`{id, sprite, bevy_source, width, height, bytes, sha256, entries}`

| id | sprite (relative to `godot/assets/world/`) | bevy_source | width×height | bytes | sha256 | entries |
|---|---|---|---|---|---|---|
| `flora` | `flora_atlas.png` | `assets/flora/flora_atlas.png` | 4064×944 | 1,017,155 | `07198fba368b56f654162e3954b86cb60a749c8ea31463c86d8e39d7c0c3de10` | 981 |
| `grass` | `grass_atlas.png` | `assets/grass/grass_atlas.png` | 512×88 | 18,811 | `871b2e33ca94d5c0b3c3850d78832f247981f99d13fcbbbedfcc4fe45544dc04` | 54 |
| `rock` | `rock_atlas.png` | `assets/rocks/rock_atlas.png` | 1020×1000 | 227,479 | `3a4704584da82380766c328430e4bba1ceda44b0dd4c81caa22bdde451327ff7` | 104 |
| `imported_rock` | `imported_rock_atlas.png` | `assets/rocks/imported_atlas.png` | 1024×780 | 167,250 | `2bfb50069eef15670c87468a02366c27d03df140cf3cb90b19b414ebcc24b9de` | 76 |

The four `sha256` values equal the source files' hashes (`sha256sum` verified); atlas copies
are byte-identical.

### 3.3 `biomes[]`

`{index, name, display_name}` in `terrain_smooth::Biome::ALL` order:

| index | name (key) | display_name |
|---|---|---|
| 0 | `EmeraldMeadow` | Emerald Meadow |
| 1 | `AutumnWoodland` | Autumn Woodland |
| 2 | `BorealTaiga` | Boreal Taiga |
| 3 | `SnowyAlpine` | Snowy Alpine |
| 4 | `GloamfenMarsh` | Gloamfen Marsh |
| 5 | `SunlitSavanna` | Sunlit Savanna |
| 6 | `SunbakedDesert` | Sunbaked Desert |
| 7 | `Rainforest` | Rainforest |
| 8 | `HighlandRock` | Highland Rock |

### 3.4 `prop_kinds[]`

`{index, name, display_name, variant_count, is_tree, is_rock, footprint, canopy_split}`

| index | name | display_name | variant_count | is_tree | is_rock | footprint | canopy_split |
|---|---|---|---|---|---|---|---|
| 0 | Oak | Oak | 12 | true | false | trunk | true |
| 1 | AutumnOak | Autumn Oak | 12 | true | false | trunk | true |
| 2 | Pine | Pine | 12 | true | false | trunk | true |
| 3 | SnowPine | Snow Pine | 12 | true | false | trunk | true |
| 4 | Acacia | Acacia | 12 | true | false | trunk | true |
| 5 | JungleTree | Jungle Tree | 12 | true | false | trunk | true |
| 6 | DeadTree | Dead Tree | 12 | true | false | trunk | true |
| 7 | Cactus | Cactus | 8 | false | false | stem | false |
| 8 | Rock | Rock | 20 | false | true | rock | false |
| 9 | Bush | Bush | 6 | false | false | none | false |
| 10 | FlowerClump | Flower Clump | 4 | false | false | none | false |
| 11 | GrassTuft | Grass Tuft | 6 | false | false | none | false |
| 12 | Reeds | Reeds | 3 | false | false | none | false |
| 13 | Glowcap | Glowcap | 4 | false | false | none | false |

`footprint` is the collision class the runtime uses: `trunk` (trees, a disc at the base),
`stem` (cactus disc), `rock` (measured per-foot ellipses), `none` (soft, walk-through).

### 3.5 `grass`

`{atlas: "grass_atlas.png", variant_count: 6, biomes: [...9 keys...], note}`. GrassTuft
always resolves from the G1 grass atlas (`grass_sprite_for(variant % 6, biome)`) for every
biome — 6 variants × 9 biomes = 54 entries, all from `grass_atlas.png`.

### 3.6 `rock`

Runtime constants and algorithm summaries for rocks (the per-entry fields are in §3.8):

```json
"footprint": {"band_rows": 8, "foot_depth": 0.42, "min_half_width": 4, "note": "..."},
"shadow_mode": {"sprite_silhouette": 1, "rock_cast_mask": 2, "rock_cast_mask_no_contact_ellipse": 3},
"strip_baked_shadow_band": true,
"solid_size_classes": ["boulder", "outcrop", "spire", "giant"],
"bury": {"seated_percent": 50, "light_percent": 32, "light_fraction": [0.05, 0.10],
         "deep_fraction": [0.12, 0.20], "max_fraction": 0.22, "max_rows": 16,
         "min_body_rows": 6.0, "note": "..."}
```

### 3.7 `counts`

```json
"counts": {
  "entries": 1215,
  "per_biome": [135, 135, 135, 135, 135, 135, 135, 135, 135],
  "per_kind": [{"name": "Oak", "count": 108}, ...],
  "by_atlas": [{"sprite": "flora_atlas.png", "entries": 981}, ...],
  "with_footprints": 918, "rocks": 180, "rocks_solid": 90, "rocks_split_feet": 10,
  "trees": 756, "trees_with_canopy_split": 754
}
```

### 3.8 `entries[]` — one object per `(biome, kind, variant)`

Order: biome-major, then kind, then `variant` ascending (identical to `PropArt::build`).

| field | type | meaning |
|---|---|---|
| `biome` | int | biome index (0..8, §3.3) |
| `biome_name` | string | biome key, e.g. `"EmeraldMeadow"` (the key used by flora/grass/rock atlases) |
| `kind` | int | prop-kind index (0..13, §3.4) |
| `kind_name` | string | kind key, e.g. `"Oak"`, `"FlowerClump"` |
| `variant` | int | `0..variant_count(kind)` |
| `sprite` | string | atlas file name relative to `godot/assets/world/` |
| `atlas` | string | atlas id: `flora` / `grass` / `rock` / `imported_rock` |
| `rect` | `[x,y,w,h]` | source rect in that atlas PNG (ints; exact crop, never trimmed/padded) |
| `width`, `height` | int | rect size (= sprite size) |
| `base_offset_y` | int | rows below the base line (baked contact-shadow rows); see §5.1 |
| `base_row` | int | `height - 1 - base_offset_y` = lowest body row index in the rect |
| `source_id` | string | atlas entry id (`meadow_birch_small`, `grass_meadow_short`, `imp_…`, `rock_…`) — from the mirrored lookup, pixel-verified |
| `footprints` | `[[dx,dy,rx,ry], …]` | solid ground ellipses, sprite-local, empty = walk-through; see §5.2 |
| `is_rock` | bool | `kind == Rock` |
| `is_tree` | bool | kind in the 7 tree kinds (includes `DeadTree`) |
| `rock_solid` | bool | `rock_scatter_is_solid(variant)` (true only for solid rock slots; false for all non-rocks) |
| `rock_split_feet` | bool | `is_rock && footprints.len() > 1` (arches / split outcrops) |
| `shadow_mode` | int | 1 = visible-sprite silhouette + contact ellipse; 2 = rock cast mask + contact; 3 = rock cast mask without the central contact ellipse (split feet) |
| `strip_baked_shadow` | bool | true for rocks: clear translucent pixels in rows `base_row+1..height` before drawing (§5.4) |
| `canopy_split_y` | int | tree only: row from the sprite top where the lagging front crown layer starts; `-1` = no split (single layer) |
| `rock_bury_body_rows` | int | rocks: `height - base_offset_y` (passed as `body_rows` to `rock_bury_rows`); 0 for non-rocks |
| `rock_bury_max_rows` | int | rocks: `round(min(body_rows*0.22, 16))`, the max burial; 0 for non-rocks |

Example (one line in the file; pretty-printed here):

```json
{"biome": 0, "biome_name": "EmeraldMeadow", "kind": 8, "kind_name": "Rock", "variant": 18,
 "sprite": "rock_atlas.png", "atlas": "rock", "rect": [655, 125, 121, 97],
 "width": 121, "height": 97, "base_offset_y": 5, "base_row": 91,
 "source_id": "rock_meadow_giant_arch",
 "footprints": [[-43.5, -6.2999997, 15, 6.2999997], [42.5, -5.8799996, 14, 5.8799996]],
 "is_rock": true, "is_tree": false, "rock_solid": true, "rock_split_feet": true,
 "shadow_mode": 3, "strip_baked_shadow": true, "canopy_split_y": -1,
 "rock_bury_body_rows": 92, "rock_bury_max_rows": 16}
```

Other samples (see §8 for pixel-hash verification):

| biome / kind / v | atlas + rect | dims | base | source_id | footprints | canopy |
|---|---|---|---|---|---|---|
| EmeraldMeadow / Oak / 0 | flora `[1324,642,129,142]` | 129×142 | 6 | `meadow_birch_small` | `[[0,0,7.5,7.5]]` | 82 |
| EmeraldMeadow / Rock / 0 | rock `[619,928,30,26]` | 30×26 | 3 | `rock_meadow_small_01` | `[]` | -1 |
| EmeraldMeadow / Rock / 14 | imported `[824,58,30,24]` | 30×24 | 4 | `imp_emeraldmeadow_pair_alt` | `[]` | -1 |
| EmeraldMeadow / Rock / 17 | imported `[526,58,53,54]` | 53×54 | 4 | `imp_emeraldmeadow_pile_alt` | `[[-0.5,-10.92,26,10.92]]` | -1 |
| EmeraldMeadow / GrassTuft / 0 | grass `[409,66,15,18]` | 15×18 | 4 | `grass_meadow_short` | `[]` | -1 |
| BorealTaiga / Pine / 0 | flora `[2076,2,188,215]` | 188×215 | 8 | `taiga_fir_giant` | `[[0,0,7.5,7.5]]` | 86 |
| GloamfenMarsh / SnowPine / 2 | flora `[299,467,143,172]` | 143×172 | 7 | `alpine_frost_birch` | `[[0,0,7.5,7.5]]` | 99 |
| Rainforest / Glowcap / 0 | flora `[2347,791,43,35]` | 43×35 | 4 | `glowcap_teal_cluster` | `[]` | -1 |
| HighlandRock / Cactus / 0 | flora `[2223,791,37,35]` | 37×35 | 5 | `cactus_agave_desert` | `[[0,0,7,7]]` | -1 |

## 4. Counts

* 9 biomes × 14 kinds × variants = **1215 entries**; 135 per biome.
* Per kind (×9 biomes): Oak/AutumnOak/Pine/SnowPine/Acacia/JungleTree/DeadTree **108 each**
  (12 variants), Cactus **72** (8), Rock **180** (20), Bush **54** (6), FlowerClump **36**
  (4), GrassTuft **54** (6), Reeds **27** (3), Glowcap **36** (4).
* By atlas: flora **981**, grass **54**, rock **104**, imported_rock **76**.
* Footprints: **918** entries (756 trees + 72 cacti + 90 solid rocks); soft kinds and
  pebble/small rocks have none. Rocks: 180 total, **90 solid**, **10 split-feet**
  (EmeraldMeadow v12/v18, AutumnWoodland v12, BorealTaiga v12/v18, SnowyAlpine v18,
  GloamfenMarsh v18, SunlitSavanna v12, Rainforest v18, HighlandRock v18).
* Trees: 756, **754 with a canopy split**. The 2 without: `DeadTree v2` in EmeraldMeadow and
  Rainforest (`coastal_driftwood_dead`, 84×27; body < 32 px → `None`, matching runtime).
* Shadow modes: 1 ×1035, 2 ×170, 3 ×10.
* Sprite dimensions: height 17..257, width 15..304, `base_offset_y` 2..10.

## 5. Anchor & rendering contract

### 5.1 Base line (all sprites)

`SpriteImage { width, height, pixels (RGBA8 row-major from top), base_offset_y }`.
`base_offset_y` = number of sprite rows **below** the prop's base line (the baked ground
shadow). The base line is the bottom edge of row `base_row = height - 1 - base_offset_y`;
rows `base_row+1 .. height` are the `base_offset_y` shadow rows. The horizontal anchor is the
sprite centre (x = width/2).

Bevy places the sprite with anchor `(0, -0.5 + base_offset_y / height)` (y up), i.e. the
point `height - base_offset_y` px from the top is the base point; props are snapped to whole
virtual pixels first: `base_x = p.x.round()`, `base_y = p.screen_y.round()` where
`screen_y = y - z(x,y)`. In Godot (y down), with the base point `(base_x, base_y)`:

```gdscript
# rect = [x, y, w, h] in the atlas (ints); Godot JSON returns floats -> int()
var top_left := Vector2(base_x - width * 0.5, base_y - (height - base_offset_y))
# Sprite2D with centered = false, region_enabled = true, region_rect = Rect2(rect):
#     sprite.position = top_left
# Equivalent with centered = true:
#     sprite.position = Vector2(base_x, top_left.y + height * 0.5)
```

Sorting: Bevy uses `sort_depth = y + (y - screen_y)` = `y + z` (true view depth of the base
point); y-sorted against the player (player z 1.5) and other world layers. Base point on
screen: `base_y = y - z`; the prop's world `y` (not the projected row) is its depth key.

### 5.2 Footprints (solid ground ellipses)

`footprints` are ellipse half extents `rx`/`ry` in px and a centre offset `(dx, dy)` from the
base point (sprite-local: x right, y DOWN; `dy` is negative = up-screen). Runtime colliders:
`(x + dx, y + dy, rx, ry)` in world coords, blocking the player's 9×5 feet box expanded by
the ellipse. Rules (`runtime.rs:417-510`):

* Trees: one disc centred on the base point, radius `clamp(width*0.11, 3.6, 7.5)` (DeadTree:
  `clamp(width*0.12, 3.2, 6.5)`).
* Cactus: one disc, `clamp(width*0.26, 3.6, 7.0)`.
* Rock: `rock_footprints` — look at the lowest **8** rows above the base line
  (`base_row+1-8 ..= base_row`); a column is opaque when any pixel there has alpha ≥ 128.
  Every contiguous opaque run yields an ellipse with `rx = run/2` (runs with `rx < 4` are
  skipped), `ry = clamp(rx * 0.42, 4, 16)`, `dx = (run_start + run_end)/2 - width/2`,
  `dy = -ry`. Splits (arches, twin boulders) give two ellipses; the walkable opening stays
  free. Pebble/small rock slots (`rock_scatter_is_solid(variant) == false`) get **no**
  footprints even though art may exist.
* Bush, FlowerClump, GrassTuft, Reeds, Glowcap: never block (`[]`).

### 5.3 Tree canopy split (front crown layer)

For the 7 tree kinds `tree_canopy_split_y` (`runtime.rs:911`) scans the canopy band
40–62 % of the body height above the base for the darkest wide row (alpha ≥ 128 pixels,
score `mean_luma + |(1 - y/body_bottom) - 0.5| * 12`, coverage ≥ 0.6 × median) and returns
that row index from the sprite top; `None` → `-1` in the manifest. Bevy spawns a second
"front crown" quad of the same sprite that keeps only pixels below a wavy cut at
`split_y` (wave phase `(w*0.37 + h*0.11) % TAU`, 62 % sway amplitude, sorts +0.08 above the
back layer; the back layer owns shadow/reflection). A faithful port is optional polish: the
sprite is correct without the split; the manifest gives the row for all 754 eligible trees.

### 5.4 Rocks: visible pixels, cast shadow mask, shadow modes, burial

For `is_rock` entries the runtime does four things with the crop:

1. **Visible pixels** (`strip_baked_shadow_band`, `runtime.rs:600`): for rows
   `base_row+1 .. height`, every pixel with alpha < 255 is cleared to `(0,0,0,0)` (opaque
   pixels and all body rows above the base line stay). The atlas copies still contain the
   baked band; apply this clipping when drawing (`strip_baked_shadow = true`).
2. **Cast-shadow source mask** (`rock_cast_shadow_mask`, `runtime.rs:541`), built from the
   *original* crop pixels (before step 1), same `width`/`height`/`base_offset_y`:
   * solid = alpha ≥ 0.85 (`217/255`); for each row `0..=base_row` from the first to the last
     solid pixel write RGBA `(255,255,255,a)` with `a = 255` for solid columns, `128` for
     the gaps in between (the soft fill for arches/cracks); rows below `base_row` stay empty;
   * foot grounding: `body_rows = base_row+1`, `foot_rows = clamp(round(body_rows*0.16), 8,
     body_rows)`, `foot_top = base_row+1-foot_rows`; in every column take the lowest solid
     pixel in `foot_top..=base_row` and fill it solid down to `base_row`.
   `shadow_mode` 2 = use this mask + a contact ellipse; 3 = use this mask **without** the
   central contact ellipse (split feet, `rock_split_feet`). Non-rocks use mode 1: visible
   sprite silhouette (alpha cutoff 0.85) + contact ellipse.
3. **Grounding / burial** (`rock_bury_rows`, `runtime.rs:641`): deterministic per world
   cell + variant; the effective base offset becomes `base_offset_y + bury` — the sprite is
   clipped below the raised ground line and shadow, reflection and occlusion reuse the same
   offset. `body_rows = height - base_offset_y` (`rock_bury_body_rows`); if `body_rows < 6`
   → 0. Pseudocode (wrapping 64-bit unsigned arithmetic):

   ```
   h = (floor(x) as i64 as u64) * 0x9E3779B97F4A7C15
     ^ (floor(y) as i64 as u64) * 0xC2B2AE3D27D4EB4F
     ^ variant * 0x165667B19E3779F9
   h ^= h >> 30;  h *= 0xBF58476D1CE4E5B9;  h ^= h >> 27
   h *= 0x94D049BB133111EB;  h ^= h >> 31
   roll = h % 100
   frac = 0                          if roll < 50
        = 0.05 + ((h >> 8) % 6)*0.01 if roll < 82
        = 0.12 + ((h >> 8) % 9)*0.01 otherwise
   if frac == 0: return 0
   rows = max(round(body_rows * frac), 1)
   return min(rows, round(min(body_rows * 0.22, 16)))
   ```

   (~50 % seated, ~32 % lightly planted, ~18 % deeply planted; max = `rock_bury_max_rows`.)
   GDScript note: `>>` is arithmetic on negative ints; emulate logical right shift with
   `(h >> n) & ((1 << (64 - n)) - 1)` or port with 2×32-bit limbs. Burial is visual only —
   skipping it keeps every rock fully seated.
4. **Baked rock shading** (`rock_shade::bake_rock_shade`, `rock_shade.rs:372`: R/G normal
   xy, B ridge/cavity, A tone code + 8-swatch ramp) is **not** in this manifest; see §9.

### 5.5 Grass tufts

GrassTuft uses `grass_atlas.png` for all 9 biomes (v0 short, v1 lush, v2 tall, v3 seed,
v4 clover, v5 wide), `base_offset_y` 4 on every entry. It is a normal entry — nothing
special is needed beyond the rect + anchor. (The Bevy terrain painter also has a separate
ground-grass paint step from `crates/terrain_smooth/src/grass_paint_data.rs`; that is
terrain tile art, not prop art, and is out of scope here.)

## 6. Player 8-dir atlas (`godot/assets/player/`)

Copied from `godot/tests/golden/player/` (dumped by `godot/tools/ref_dump` `player` mode):

| file | size | bytes | sha256 |
|---|---|---|---|
| `atlas.png` | 120×3328 | 167,051 | `cd63cbf78ffb37c712ef32fb957f64914b3299d22ea68a0f30a1538c000c73d2` |
| `manifest.json` | — | 4,161 | `ee36e534acb6c0be8e62a6690dfd2f73b35827defab4d688594759355cdf4efd` |
| `shadow_0.png` | 18×6 | 228 | `ca3ef7d5df6dd1ad76a8623e2737ff437accad740abfc4a9b64752da4218be0c` |
| `shadow_1.png` | 14×5 | 192 | `e4d858f43c29c0449745083fdd7e40fe476cdf0b7c271098ff80b249100eab40` |
| `shadow_2.png` | 10×4 | 165 | `ba6c4d196300185763be864394f2266fb418cc1cbb689ec26b3a3dac3fbbedc7` |

Schema stays `pixel_water_sim.player_golden/v1`: cell 20×32, 13 clips × 8 dirs, row =
`anim_index*8 + dir_index` (anim-major; dirs clockwise from Down: down, down_left, left,
up_left, up, up_right, right, down_right), col = frame; atlas grid 6×104. Manifest has
`cell`, `anims[]`, `atlas{cell_w, cell_h, cols, rows, png}`, `dirs[]`, `shadows[]`.

`godot/scripts/player_art.gd` **already supports these paths** — no edit was needed:

* `ATLAS_MANIFESTS` (lines 32–36) = `res://assets/player/player_manifest.json`,
  `res://assets/player/manifest.json`, `res://tests/golden/player/manifest.json`;
  `load_manifest()` (line 127) picks the first existing file → now `assets/player/manifest.json`.
* `SHADOW_DIRS` (line 27) = `res://assets/player`, `res://tests/golden/player`;
  `_find_shadow_dir` (line 83) picks `assets/player` → `shadow_textures()` loads the three
  PNGs from there.
* `atlas_texture()` (line 248) loads `png` beside the found manifest → `assets/player/atlas.png`.

Verified headless (Godot 4.8.stable): `load_manifest()._path ==
"res://assets/player/manifest.json"`, grid 6×104, `atlas_texture` 120×3328,
`frame_region("Walk", dir 0, frame 5) == Rect2(100, 768, 20, 32)`,
`frame_region("Swim", dir 7, frame 0) == Rect2(0, 3296, 20, 32)`, all three shadows load from
`assets/player` with their right sizes, and the existing `res://tests/test_player.gd` still
passes **269 passed, 0 failed** (it exercises the loader and compares the atlas cell against
`tests/golden/player/frames/idle/down_0.png`).

Not copied: `atlas.rgba`, `shadow_*.rgba`, per-frame PNGs under `frames/` and the 4× sheets
under `sheets/`. The manifest mentions those paths, but `player_art.gd` never reads them
(it decodes `atlas.png` and the shadow PNGs itself). If a later consumer wants them, copy
from the golden dir or rerun ref_dump.

## 7. Verification evidence

All checks were run against the committed output on 2026-12-28.

1. **Tool self-check (hard assertions, every entry):** 1215/1215 entries resolved to an
   in-bounds rect in one of the 4 atlases whose crop is **pixel-identical**
   (`Vec<u8>` equality) to `prop_sprite()`'s `SpriteImage.pixels`, with matching
   width/height/`base_offset_y`; every sprite has > 0 non-zero-alpha pixels;
   `pixels.len() == w*h*4`; `base_offset_y < height`; no fallback warnings. All 1215 sprites
   came from the four atlases (no procedural Pixel-Crawler fallback).
2. **Independent Python re-implementation** (reads only the manifest + copied PNGs;
   Pillow): re-derived `footprints` for all 1215 entries (trunk/stem discs + rock column
   runs), `canopy_split_y` for all 756 trees, `base_row`, rect bounds, non-zero alpha, and
   checked that every non-stripped sprite has pixels in its shadow rows. Result:
   `checked=1215 bad_rect=0 bad_alpha=0 bad_footprints=0 bad_canopy=0 bad_base_row=0
   non_rock_without_shadow_rows=0`.
3. **Godot 4.8 headless** (`godot/tools/world_bake/check_assets.gd`, run from the repo root:
   `godot --headless --path godot --script "$PWD/godot/tools/world_bake/check_assets.gd"`):
   manifest parses as JSON; 1215 entries; 9 biomes / 14 kinds; unique `(biome,kind,variant)`
   keys; all 4 atlas files exist; all rects inside their atlas; flora atlas decodes in Godot
   at 4064×944; first entry's rect has 10,898 opaque pixels; all player-loader checks above
   (§6). Output ends `RESULT failed=0`, exit 0.
4. **Determinism:** two consecutive `world_bake` runs produce byte-identical output
   (`sha256sum` diff empty); `world_bake --check` prints `UP TO DATE` and exits 0. Manifest
   sha256 `efb862733fae744c1f38ad41438f5204b6af34359b2a45f5ee4636e74aa51287`.
5. **Atlas copies:** `sha256sum godot/assets/world/*.png` equals the hashes of
   `assets/flora/flora_atlas.png`, `assets/grass/grass_atlas.png`,
   `assets/rocks/rock_atlas.png`, `assets/rocks/imported_atlas.png` (byte-identical).
6. **Sample pixel parity** (sha256 of the RGBA crop bytes, first 16 hex; computed separately
   with Pillow from the copied atlas PNG + manifest rect — the manifest itself stores no
   per-sprite pixel hash): EmeraldMeadow/Oak/v0 `4e70006003aecdbf`, EmeraldMeadow/Rock/v17
   `12e12b7bbf3fcf92`, EmeraldMeadow/Rock/v0 `6acb37b35fb7f4b8`, EmeraldMeadow/GrassTuft/v0
   `c2e248d193c486fd`, GloamfenMarsh/SnowPine/v2 `2903d2778e6c1124`,
   BorealTaiga/Pine/v0 `0ff69c32367352cb`, EmeraldMeadow/Rock/v18 `dc6bf1885ea34948`,
   HighlandRock/Cactus/v0 `5eff8843b588712f`, Rainforest/Glowcap/v0 `d3015dfc3c95d5fc`.
   (The tool's own pixel parity check covers all 1215, not just these.)
7. **Existing player test:** `godot --headless --path godot --script res://tests/test_player.gd`
   → `PLAYER TEST: 269 passed, 0 failed`.
8. **Crate unit tests** (`cargo test --release --offline` on the included modules): 17 passed,
   3 failed, all expected/unrelated:
   * `smooth_terrain::art::tests::player_frames_and_shadow_exist` — fails only because
     `player_art` is stubbed in the baker (by design; player art is ref_dump's job).
   * `terrain::art::prop_tests::pack_prop_sprites_are_sane_for_every_biome` and
     `smooth_terrain::art::tests::trees_are_native_hero_sized_without_upscaling` — **pre-existing
     stale size bounds in the Bevy repo**: the current flora atlas has giants up to 304×257
     (e.g. `savanna_acacia_giant` 304×253, `marsh_dead_giant` 119×257), while those tests
     still assert ≤ 290×232 (art.rs) / ≤ 232 (smooth art.rs). The baker faithfully emits the
     actual sprites (max 304×257); the tests were not modified (Bevy repo is read-only here).

## 8. Limitations / gaps / follow-ups

* **Not baked: rock cast-shadow mask and rock shading data.** `rock_cast_shadow_mask` (§5.4)
  and `rock_shade::bake_rock_shade` (`runtime.rs:826`, `rock_shade.rs`) are derived per-pixel
  textures. The manifest gives the pixels (atlas rect) + all constants + the mask algorithm,
  so Godot can compute the mask at load (or follow up with a small exporter that writes mask/
  shade atlases). Without them, draw rocks with the visible sprite only (optionally strip
  the baked band, `strip_baked_shadow = true`); the rock still renders correctly, just with
  the static baked band instead of Bevy's dynamic sun/moon shadow.
* **Not included (separate art systems, out of this task):** world-life water rocks / shore
  stones / reeds / lotus / fish / critters (`src/smooth_terrain/world_life.rs`,
  `water_live.rs`; they use their own procedural canvases + `rock_import::water_rock_sprite`),
  authored landmarks (`src/terrain/author.rs`), the terrain itself and grass ground paint
  (`crates/terrain_smooth`), fire/weather/FX sprites. `rock_import` also exposes non-scatter
  pools (coastal, special, water) that the scatter manifest does not list; their entries are
  in the same `imported_rock_atlas.png` if a later step needs them.
* **Raw sheet rects, no trimming:** every entry is exactly the atlas rect (the Bevy crop).
  Some atlas sprites have transparent padding inside their rect; do not further trim if you
  want pixel parity with Bevy's shadows/masks (rect pixels are what the runtime samples).
* **Player manifest references files not copied:** `frames/`, `sheets/`, `atlas.rgba`,
  `shadow_*.rgba` (see §6); the current loader doesn't read them.
* **`source_id` is best-effort metadata:** resolved by the mirrored atlas-selection logic and
  verified against pixels; if two atlas entries had identical pixels, the rect is the one
  the Bevy selection logic chooses. No such ambiguity produced warnings in this bake.
* **Stale Bevy tests/README numbers:** the repo's `src/terrain/art.rs` tests still assume
  max tree 290×232 (actual max 304×257) and the `flora_atlas.rs` doc comment says ~72–204 px
  giants (actual up to 257 px tall); `flora_data.rs` was regenerated after those bounds were
  written. The manifest reflects the actual current art. The Bevy repo files were not
  touched.
* **Regeneration coupling:** `world_bake` embeds the atlas PNGs and includes the Bevy art
  sources at compile time; after changing any of them, rebuild (`cargo build --release
  --offline`) then re-run and `--check`. Player assets regenerate via `ref_dump player` +
  re-copy, independent of `world_bake`.
* **Godot JSON types:** all numbers arrive as `float`; convert rects/indices with `int()`.
  Float footprints are emitted as shortest round-trip `f32` text (e.g. `-6.2999997` is the
  exact f32 `-6.3` rounded for printing — use them as `float` directly).
