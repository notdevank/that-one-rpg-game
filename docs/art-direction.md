# Art Direction — Fantasy RPG

Status: working contract, v1 (2026-12-26). Owned by the project; update it when a rule
changes rather than letting the code drift away from it.

## 1. Game frame

- **Player fantasy:** a wandering adventurer in a sunlit high-fantasy frontier — fight, loot,
  quest, cast magic, explore overgrown ruins and timber-framed villages across distinct biomes.
- **Genre lane:** sunlit high-fantasy. Bright, saturated, warm. Charming and readable — never
  grimdark, never photoreal.
- **Camera:** 3/4 top-down (Zelda/Stardew-like, **not** isometric). Square 16px ground cells, no
  diamonds. Only **south** cliff faces are drawn; elevation changes on the other sides read as a
  bright rim on the high side + a cool shadow on the low side. Wall cells occupy their own grid
  rows; nothing is row-shifted globally.
- **View:** 480×270 virtual pixels, nearest filtering, integer scales only (2× default window =
  960×540; 3× = 1440×810; 4× = 1920×1080). Every asset is judged at 1× and 3×.
- **Engine:** Bevy 0.20 (Rust). Terrain is streamed as per-chunk painted textures (16×16 cells of
  16px = 256×256px per chunk); chunk art is procedural and deterministic from the seed.

## 2. Shape, value and light

- **Shape language:** chunky, readable silhouettes. Nature = organic rounded lobes; built things =
  sturdy timbers and stone planes, with the roof mass dominating a building's upper ~60%. Small
  objects get one clear gesture (a chest's lid, a signpost's arrow, a rune stone's glyph).
- **Value structure:** ground sits in mid-values and stays calm; props add contrast; characters
  and highlights pop. Every material gets a 3–4 tone ramp (shadow → base → highlight, plus an
  accent when needed). No material is flat single-tone.
- **Light:** top-left sun. Highlights are warm; shadows are cool and hue-shifted. Contact shadow
  under every prop/building base; characters and props get a soft translucent ellipse shadow.
- **Line:** 1px cool-dark outline (`[24, 28, 38]`-like), never pure black. No anti-aliasing, no
  gradients, no blurred pixels. A 1px dark line also separates a cliff/Wall face from its ground.
- **Detail density:** big cel clusters first, sparse accents second. Surface reads clean at 1×;
  if a pixel doesn't help the silhouette, the material or the read, delete it.
- **Built-world look (v2):** sun-bleached limestone and warm plaster, rounded terracotta tile
  roofs, patinated verdigris copper domes and caps, carved wood, brass, dark iron, teal cloth,
  cyan rune-light. Curved roofs, arches and carved plinths belong to this world; the early
  golden-thatch timber-frame cottage look is retired. Depth comes from 4–5 tone ramps,
  under-eave/under-plinth AO, cast shadow bands, recessed door/window reveals with inner glow,
  and glow halos — not from 1px texture ticks.
- **Biomes:** nine palettes — Emerald Meadow, Autumn Woodland, Boreal Taiga, Snowy Alpine,
  Gloamfen Marsh, Sunlit Savanna, Sunbaked Desert, Rainforest, Highland Rock. Biome identity comes
  from the palette + detail stamps in `crates/terrain_engine/src/biome.rs`; props reuse the biome
  prop palette (`PropPalette`) and fantasy objects use the shared roles in `src/terrain/author.rs`.

## 3. Technical contract

| Rule | Value |
|---|---|
| World cell | 16×16 px |
| Chunk | 16×16 cells = 256×256 px painted texture |
| Elevation tiers | 0..=3, 16px per tier; ramps/stairs 2 cells wide |
| Character size | explorer 20×28 px; 4 facings × idle/walk frames minimum |
| Scatter props | trees ~28–52 px tall, rocks/bushes/tufts 10–24 px |
| Authored props | footprint in cells + base anchor; sprite can overhang rows behind |
| Anchor | base line at the sprite's bottom contact row; `base_offset_y` = shadow rows below it |
| Y-sort | by base-line world Y; footprints only control collision/interaction |
| Alpha | binary (0 or 255) except the soft ground-shadow rows |
| Filtering | nearest, no mipmaps; sRGB |
| Scale | integer only (1×–4×); no fractional scaling |
| Colour | no loose hex in sprite maps — palette roles only |

**3/4 asset rules:** tall props grow upward from the base anchor and may overhang rows behind
without collision; collision lives in the footprint cells at the base. Buildings show a roof mass
plus a visible south wall, with the door in the south wall. Doors switch to an interior map on the
same 16px grid.

**Exclusions:** no copied third-party asset-pack art (only our own, code-drawn or pixel-map
authored). Web references are for craft study only. AI-generated images, if ever used, are drafts
that must be redrawn/normalized onto the grid and palette before they enter the repo.

## 4. Pipelines

- **Procedural terrain** — `crates/terrain_engine/src/paint.rs` paints ground cel clusters, biome
  transitions, cliff faces and ramps as a pure function of seed + world coordinates (chunk
  seamless). `src/terrain/art.rs` paints the explorer and scatter props with the same palette.
- **Terrain rendering rules (tile pass v1):** ground is flat cel clusters from two world-space
  fields (no grain noise): base mid-tone, darker low patches, and light clusters with a 1px
  sunlit top rim plus a 1px cast shadow on the pixel below. Biome borders are painted once by the
  south/east cell as neighbour-toned clumps and detached clumps, never salt stipple. Cliff faces
  get a scalloped lip, 2–3 strata with sparse joints/cracks, 1px run outlines and a 2px dark base
  contact. Ramps are 8px-pitch stairs: 2px bright nosing, 2px tread, 3px dark riser, 1px outline.
  Details are 1–2 coherent 5–7px clumps per chosen cell, kept clear of the 2px ledge frame.
- **Authored hero objects** — `src/terrain/author.rs`: sprites are text **pixel maps** (rows of
  single-character palette keys, `.` = transparent) compiled to `SpriteImage`, with a shared
  fantasy palette and an `AuthoredProp` registry (stable id, name, footprint cells, tags, art
  function). New objects are added by adding a pixel map + one registry entry.
- **Previews** — static PNGs only; no GUI playtests (the user gives visual feedback after
  playing). `terrain_preview` renders chunk regions, the 9-biome sheet, props sheet, player sheet.
  `author_preview` renders the fantasy style board on real terrain and the authored-object sheet.
  Every render is deterministic from the seed.
- **Verification:** `cargo test -p terrain_engine --lib`, `cargo test -p pixel_water_sim --lib`,
  render previews, inspect them with the image viewer at 1× and 3×, check anchors and seams.
- **Provenance:** all current terrain and object art is original to this project, authored in
  code in this repository. Reference material (Slynyrd, Red Blob, Tiled/LDtk docs) lives in
  `docs/terrain-engine-research.md`; no third-party files are vendored.

## 5. Core palette roles

Explorer (`src/terrain/art.rs`):

| Role | Swatch |
|---|---|
| outline | `[24, 28, 38]` |
| hood hi / mid / dark / back | `[110,192,108]` / `[66,140,86]` / `[38,92,62]` / `[52,116,78]` |
| skin / shade | `[242,202,166]` / `[202,156,124]` |
| tunic hi / base / shade | `[246,210,132]` / `[232,180,96]` / `[186,132,66]` |
| trousers hi / base / shade | `[112,116,140]` / `[84,86,108]` / `[58,60,82]` |
| boot hi / base | `[122,82,54]` / `[84,54,36]` |

Emerald Meadow ground ramp: `[42,94,60]` → `[74,144,72]` → `[124,190,90]` → `[172,220,106]`.

Authored fantasy-object palette (`src/terrain/author.rs`; the only place colours are written
as numbers, pixel-map keys map to these roles):

| Group | Roles (highlight → shadow) |
|---|---|
| outline | OUTLINE `[24,28,38]` |
| limestone | STONE_HI `[255,244,214]`, STONE_LIGHT `[238,224,190]`, STONE_MID `[206,190,168]`, STONE_SHADOW `[158,148,166]`, STONE_DEEP `[106,104,144]` |
| plaster | PLASTER_HI `[255,248,226]`, PLASTER_LIGHT `[244,232,204]`, PLASTER_MID `[220,204,176]`, PLASTER_SHADOW `[182,164,164]` |
| terracotta tile | TILE_HI `[255,190,142]`, TILE_LIGHT `[242,150,104]`, TILE_MID `[208,108,82]`, TILE_SHADOW `[152,80,90]`, TILE_DEEP `[98,64,96]` |
| verdigris copper | COPPER_HI `[200,244,222]`, COPPER_LIGHT `[138,214,194]`, COPPER_MID `[82,176,166]`, COPPER_SHADOW `[48,128,136]`, COPPER_DEEP `[34,82,110]` |
| carved wood | WOOD_HI `[218,170,122]`, WOOD_LIGHT `[180,128,90]`, WOOD_MID `[136,90,72]`, WOOD_SHADOW `[90,60,68]`, WOOD_DEEP `[58,42,60]` |
| iron | IRON_HI `[188,202,220]`, IRON_MID `[126,140,166]`, IRON_SHADOW `[80,88,118]` |
| brass / gold | GOLD_HI `[255,238,166]`, GOLD_MID `[240,190,88]`, GOLD_SHADOW `[182,122,62]`, GOLD_DEEP `[112,76,64]` |
| teal cloth | TEAL_HI `[154,228,214]`, TEAL_MID `[74,166,166]`, TEAL_SHADOW `[44,106,130]`, TEAL_DEEP `[34,68,102]` |
| blossom | BLOSSOM_HI `[255,200,200]`, BLOSSOM_MID `[240,128,148]` |
| magic | MAGIC_CORE `[232,255,250]`, MAGIC_CYAN `[96,236,240]`, MAGIC_HALO `[58,176,193]`, MAGIC_DEEP `[34,104,140]` |
| warm glow | GLOW_CORE `[255,252,214]`, GLOW_WARM `[255,214,112]`, GLOW_EMBER `[255,148,78]`, GLOW_DEEP `[188,86,68]` |
| leaf / moss | LEAF_HI `[178,232,122]`, LEAF_LIGHT `[120,200,108]`, LEAF_MID `[68,152,94]`, LEAF_SHADOW `[38,100,84]` |
| ground shadow | SHADOW_RGB `[12,18,28]` at alpha 46 / 78 / 104 |

Biome ramps live in `crates/terrain_engine/src/biome.rs`.

## 6. Authored asset registry (first family)

The registry lives in `src/terrain/author.rs` (`authored_props()` / `authored_prop(id)`); this
table mirrors it for review. Every sprite is original and pixel-map authored; the 1px outline
and soft ground shadow are added by the pipeline, so maps are drawn inside those bounds.

| id | name | size (px) | footprint | tags |
|---|---|---|---|---|
| `hut` | Verdigris Wayhouse | 88×84 | 4×2 | hero, structure, solid, light |
| `chest_closed` | Brassbound Gem Chest | 16×16 | 1×1 | container, interactable, solid |
| `signpost` | Carved Waymark Signpost | 16×26 | 1×1 | interactable, decoration, solid |
| `rune_stone` | Glowing Waystone | 24×40 | 1×1 | interactable, light, solid |
| `campfire` | Campfire | 18×19 | 1×1 | interactable, light, decoration |
| `fence` | Carved Post-and-Rail Fence | 16×16 | 1×1 | structure, solid, decoration, tiles_x |
| `chest_open` | Opened Gem Chest | 16×19 | 1×1 | container, interactable, decoration |
| `well` | Verdigris Well | 32×42 | 2×1 | structure, interactable, solid |

Previews: `target/terrain_previews/author_style_board.png` (1440×810, 3×),
`author_style_board_1x.png` (480×270, true game view) and `author_style_board_sheet.png`
(4× contact sheet). Regenerate with
`cargo run --release --bin author_preview -- --out target/terrain_previews/author_style_board.png`.

## 7. Open items

- Authored tiles for paths, plazas, fields and interior kits; authored-site map format.
- Runtime (Bevy) terrain showcase + authored prop spawning.
- Hero equipment layers, NPC archetypes, monster families, 16×16 item icons.
- Parchment/iron UI kit, pixel font, VFX (fire/frost/heal hits), audio.
