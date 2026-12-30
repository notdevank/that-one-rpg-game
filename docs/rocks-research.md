# Rock Asset Research — Klyssilla 32×32 top-down set & Yavuz CC0 isometric pack

Status: research complete, pilot-verified, **integrated** (2026-12-28). Owner: project art direction.
This document records what the two newly downloaded rock packs are, where each rock type
belongs in the game, how to use it, and how to normalise it to the game's look.
**The plan was adopted the same day — see §8 for what was implemented** (imported atlas
`assets/rocks/imported_atlas.png`, scatter overrides per biome, water rocks + shore stones,
special/coastal pools, tests). After in-world review the first pass read "too bold" (§8.6), then the pebbles/shore
reads and flat 3-tone body were replaced by the final trimmed value-band build (§8.7). Sections 0–6 stay as the research record; where they say
"skip the water-rim variants", the adopted implementation refines this: cyan rims are stripped
and the water/shore layouts feed the game's own `submerge_water_rock` waterline system.

Local sources (kept outside the repo):

- `/home/devank/Downloads/Rocks by Klyssilla_Tileset_32x32.png` — the attached sheet, 1280×384.
- `/home/devank/Downloads/Rock Rock Rock/` (and `Rock Rock Rock.zip`, 3.6 MB) — 20 `*_isometric.png` sheets, 1920×960 each.

Pilot: [`tools/rock_import/normalize_pilot.py`](../tools/rock_import/normalize_pilot.py) (research only,
deterministic, no game files touched). Outputs: `target/rock_previews/import_pilot/` and the
boards listed in §5.5.

---

## 0. TL;DR verdict

| Pack | Verdict | Why |
|---|---|---|
| **Klyssilla — Rocks (32×32 top-down)** | **Use it** — the direct fit | 3/4 top-down projection matches ours; native 1:1 sizes land inside our R3 classes (big pile 53×50 → boulder, clusters 24–32 px → small, tiny pebbles → micro-scatter); 16 colourways map cleanly onto our biome ramps. Normalised sprites sit beside R3 rocks at 1× (board `rocks_style_match_klyssilla_3x.png`). |
| **Yavuz — Isometric Rock Pack, 1000 rocks (CC0)** | **Reference + curated special/giant source, not a bulk drop-in** | CC0 and huge (1000 unique shapes, 20 materials), but it is drawn for isometric 32 px tiles, has micro-textured planes, cool indigo outlines and a baked right-hand cast shadow, and runs 1.2–1.8× our scale. Only 334/1000 sprites fit our R3 size envelopes at 1:1 (mostly giant: 228) and 328/1000 after a 50 % smart downsample. Palette/outline/shadow matching works (board `rocks_style_match_yavuz_2x.png`); projection, detail density and scale still read off-style next to R3 unless reworked. |

Bottom line: adopt **Klyssilla land sprites** as the new scatter/pebble/boulder variety layer,
and treat **Yavuz** as the shape library for landmarks/ores/crystals (recoloured to R3 ramps)
with a small curated set of giant formations. Skip Klyssilla's water-rim variants; never keep
Yavuz's baked shadows.

---

## 1. What "matching our look" means — the hard contract

From [`docs/art-direction.md`](art-direction.md) v4.1 and the R3 rock library:

| Aspect | Our rule | Consequence for the new packs |
|---|---|---|
| View | 3/4 top-down, square 16 px world cells, **no diamonds**; only south cliff faces | Klyssilla's top-down rocks fit; Yavuz is isometric 2:1 (32 px tile grid) — its blocky formations tilt against our grid |
| Frame | 480×270 virtual px, nearest, integer scale, judged at 1× and 3× | Sprites must read at 1×; micro-speckle becomes noise at 1× |
| Outline | 1 px warm-umber ring, `#281c0d` family (R3 `_ol()` / `#281c0d` anchor) | Klyssilla's darkest rim is a warm dark gray (e.g. `#3e3731`), Yavuz's is indigo (`#26233c`) → add the R3 umber ring |
| Shading | Crisp faceted planes, hard stepped boundaries, 3–5 flat tones per material; **no dithering, no gradients, no 1 px tick noise** | Klyssilla is already flat-stepped; Yavuz leans on 1 px speckle/facet chips — needs flattening for true match |
| Light / value | Top-left sun; warm sunlit highlights → cool/umber deep shadows; bright classic 16-bit; must read on grass, snow, sand, clay | Rank-map every ramp onto the R3 biome StoneRamp (warm hi → cool deep) |
| Shadows | Sprites carry only a grounded contact band: RGB `(12,18,28)`, alpha 42/78/122, 3 soft steps, `base_offset_y ≥ 2` (R3 uses 4 rows). Directional cast shadows are projected live by `world_shadow_mask.wesl` from the sun/moon | **Drop** Yavuz's baked shadow (`RGB 10,10,16`, alpha 89, cast to the right) and Klyssilla's flat shadow; regenerate the R3 contact band |
| Alpha | 0/255 except soft shadow rows (only RGB 12,18,28 may be partial) | Klyssilla art is 0/255, shadow semi 102; Yavuz art 0/255, shadow 89 — strip and rebuild |
| Size classes | pebble 23–29×17–21 (med 26×19) · small 28–40×20–29 (med 33×27) · boulder 42–57×38–50 (med 52×42) · outcrop 61–79×34–56 (med 72×38) · spire 38–61×66–99 (med 48×91) · giant 92–125×74–121 (med 114×92) | Klyssilla fits 1:1; Yavuz must be selected per measured cell or scaled (see §3.5) |
| Placement | Bottom-centre anchor on a 16 px cell, y-sorted by base line; collision lives in the footprint, measured from opaque base pixels (`rock_footprints`, `primitives`); pebbles/small are walk-through | Any imported sprite needs a clean base line and tight crop; the 32 px source tile grid is not a world-cell constraint |
| Palette | R3 stone ramps `r3_palettes.py` (6 tones + warm-umber outline), dress ramps (4 tones), gem/ore ramps (6 + outline) | Every imported colour must be remapped onto these role ramps — pilot does this with a deterministic quantile map |

---

## 2. Pack A — Klyssilla, *Rocks – Asset Pack (32x32)* (top-down)

Source: <https://klyssilla.itch.io/rocks-asset-pack-32x32> (free, "Name your own price").
File: `Rocks by Klyssilla_Tileset_32x32.png` (the attached image), 1280×384 px, 32 px tiles,
2D pixel art, tags include Top-Down, No AI.

**Licence (page text, 2026-12-28):** personal & commercial use allowed · free to modify without
restrictions · credit optional (appreciated) · **may not resell or repackage** · **may not
redistribute** (also not when modified). → Normalised sprites may ship inside the game; keep the
raw sheet out of the repo / public builds; record provenance and terms.

### 2.1 Sheet anatomy

- 1280×384 = 40×12 tiles of 32×32 → **24 blocks** of 160×128 (5×4 tiles): 8 columns × 3 rows.
- **16 colourways** = 8 base + 8 accent, each existing as three strips (160×64 = 5×2 tiles):
  - **A land** — 14 sprites: 8 tiny pebbles (5–14 px wide), 2 small stones (12×18, 16×20), 3 clusters (32×31, 31×30, 24×25), 1 big pile (53×50).
  - **A water** — same 14 shapes with a cyan water rim (`#47c9c7`, 286 rim px per strip).
  - **B water** — a second shore layout, 10 sprites: 2 tiny pebbles (9×8) + 8 rocks incl. two long ledges (57×23, 48×26), clusters 32×31 / 30×24, stones 19×24 / 17×14 / 12×18 / 16×20, with cyan rim (105 rim px). **B only exists in the water-rim form.**
- Total sprite instances: 16 × (14 + 14 + 10) = **608** (counting every tiny pebble; the shop page says "300+ rocks").
- **Only 2 unique silhouettes/layouts (A and B) recoloured 16×** — the pack adds colour and pebble texture, not many new rock shapes.
- Palette: 10 opaque tones per colourway (one stepped ramp from deepest outline tone to highlight, e.g. `#3e3731 #544c45 #5f5852 #6f6761 #7e756e #827d7a #887b6e #928679 #9b9792 #b3b0a5`), flat-shaded; shadows semi-alpha 102 (`#434343` or black); cyan rim `#47c9c7`.
- Blocks: row 0 = 8 base colourways (top: A land, bottom: B water) · row 1 (top: A water in the base colourway, bottom: A land in the accent colourway) · row 2 (top: B water in the accent colourway, bottom: A water in the accent colourway).

### 2.2 Colourway → R3 ramp → biome (16 colourways)

| # | Colourway (source ramp dark → light) | Target R3 ramp | Biome | Use |
|---|---|---|---|---|
| 1 | warm light gray `#3e3731…#b3b0a5` | `MEADOW_MAIN` | EmeraldMeadow (universal pale stone) | boulder pile, clusters, pebble scatter |
| 2 | dark warm gray `#181513…#8d8a82` | `MARSH_DARK` | GloamfenMarsh | damp dark banks, shade stones |
| 3 | rosy tan `#3e2b23…#b39f7c` | `AUTUMN_MAIN` | AutumnWoodland | russet boulders |
| 4 | dark brown `#271b16…#9c8b6c` | `AUTUMN_DARK` | AutumnWoodland | shade variant of #3 |
| 5 | rust orange `#3e2515…#b39854` | `DESERT_MAIN` | SunbakedDesert | sandstone piles |
| 6 | dark rust `#27150a…#9c813b` | `DESERT_DARK` | SunbakedDesert | shade variant of #5 |
| 7 | light olive `#584e27…#dfe6aa` | `SAVANNA_MAIN` | SunlitSavanna | dry ochre stones |
| 8 | dark olive `#292108…#b5b886` | `MARSH_MAIN` | GloamfenMarsh / Savanna edge | olive bank stones |
| 9 | moss green light `#363e2d…#9eb398` | `JUNGLE_ALT` | Rainforest (also Meadow mossy look) | mossy stones |
| 10 | moss green dark `#1b2212…#6f9764` | `JUNGLE_DARK` | Rainforest | deep-shade mossy |
| 11 | terracotta red `#3e1c1c…#b38168` | `AUTUMN_WARM` | AutumnWoodland | leaf-red stones |
| 12 | dark red `#220c0c…#97644a` | `DESERT_RED` | SunbakedDesert | red canyon stones |
| 13 | slate blue light `#31323e…#a8a5b3` | `HIGHLAND_MAIN` | HighlandRock / BorealTaiga | cool slate stone |
| 14 | slate blue dark `#131418…#84828d` | `TAIGA_DARK` | BorealTaiga | dark cool stone |
| 15 | white `#787878…#fbfbfb` | `ALPINE_ALT` | SnowyAlpine | white alpine stones (snow-capped look via ramp) |
| 16 | light gray `#4e4e4e…#d1d1d1` | `COASTAL_GRANITE` | Coastal | pale shore stones |

Pilot evidence: `target/rock_previews/rocks_klyssilla_colourway_map.png` (original vs normalised
big pile on each biome ground) and `rocks_style_match_klyssilla_3x.png` (3× beside R3 natives).

### 2.3 How to use it

- **Use only the land arrangement A** from the base colourway (row 0, top strip) or accent
  colourway (row 1, bottom strip). It is the only land layout and carries the pebble scatter.
- **Do not use the water-rim variants as-is**: `#47c9c7` is not in our water palette, the rim is
  static, and our live PDE water shader draws its own shoreline, refraction and broken foam
  (`water_pixel.wesl`). Rock waterlines come from the terrain/water layer, not from baked rims.
  If B ledges are ever wanted for riverbanks, strip the cyan pixels and regrow the rim as part
  of our own shoreline paint.
- Role mapping at 1:1 (pilot sizes incl. our outline + 4 shadow rows):
  - 8 pebbles → micro-scatter / ground detail (walk-through); group 2–4 under one base line if a
    sprite is needed, or let them enrich painted ground stamps.
  - small stones 12×18, 16×20 → pebble/small decoration (walk-through).
  - clusters 32×31, 31×30, 24×25 → small rock / small outcrop (match our `small` class; keep
    walk-through unless measured as solid).
  - big pile 53×50 → **boulder** (our boulder window 42–57×38–50; normalised sprite is 55×56
    with outline + shadow).
- Because the same 2 layouts repeat in 16 colours, use Klyssilla as **variety on top of R3**
  (especially pebble/small/boulder scatter and shore stones), not as a replacement library.

---

## 3. Pack B — Yavuz, *Isometric Rock Pack – 1000 Unique Pixel Art Rocks* (CC0)

Source: <https://arsden.itch.io/isometric-rock-pack-1000-unique-pixel-art-rocks> by Yavuz
(free, "Name your own price", file `Rock Rock Rock.zip`, 3.6 MB).
**Licence (page text): "ALL FREE <3 CC0"** — no attribution required, free to modify;
page tags "No AI". Record provenance anyway.

### 3.1 Sheet anatomy

- 20 sheets, each 1920×960: **10×5 grid of 192×192 cells** (6×6 of 32 px tiles), 50 rocks per
  sheet → **1000 unique rocks** (each cell is its own drawing; not recolours of one shape).
- Row roles (middle of the pack, consistent across sheets):
  - **row 0** — single small rocks: med 50×51 (w 19–100, h 23–109)
  - **row 1** — single medium rocks: med 76×76 (w 33–134, h 44–118)
  - **row 2** — clusters / piles: med 125×90 (w 57–164, h 52–129)
  - **row 3** — formations: standing-stone pairs and rings, stacked cairns, capstone/mushroom
    rock, spires, split stones, column rows, dolmen/table, big block, fallen slabs: med 108×99
    (w 52–175, h 51–138)
  - **row 4** — large formations: standing-stone cluster, split boulder, block piles, layered
    slab stack, pointed spires, crystal-like shard fan, dolmen/arch, boulder groups, tall cairn:
    med 118×100 (w 51–174, h 63–157)
- **14 plain material sheets** (7 opaque tones): amethyst, basalt, brown, dark_gray,
  glacier_teal, granite, gray, limestone, obsidian, purple, red_rock, sand_beige, sandstone,
  slate. **6 feature sheets** (14 tones = 7 stone + 7 accent): gold_vein, ice, lava, marble,
  mossy, snowy.
- Outline = the ramp's deepest tone (indigo-leaning, e.g. gray `#26233c`); boundary is 1–2
  tones deep, not the single warm-umber ring we use.
- **Baked cast shadow:** every sprite carries a right/bottom-right shadow `RGB (10,10,16)` at
  alpha 89 only (single flat level). Our sprites must not bake directional shadows — the
  world shadow mask projects live sun/moon shadows with the 4-level Bayer dither.
- Light direction: top-left (matches ours).

### 3.2 Material type → R3 ramp → biome / use (20 types)

`R3 target` = the ramp the pilot maps the stone tones onto; `Feature` = accent ramp for the
feature tones. Audit board: `target/rock_previews/rocks_yavuz_type_map.png`.

| Sheet | Tones | Material read | R3 target ramp | Feature target | Where it belongs | Use notes |
|---|---|---|---|---|---|---|
| `gray` | 7 | cool neutral gray boulder | `MEADOW_MAIN` | — | EmeraldMeadow · Coastal · Savanna · ruins | generic boulder/formation scatter, ruin blocks |
| `dark_gray` | 7 | dark slate-gray stone | `MARSH_DARK` | — | GloamfenMarsh · BorealTaiga · Rainforest shade | damp dark banks, cave mouths, twilight stones |
| `brown` | 7 | warm brown ironstone | `AUTUMN_MAIN` | — | AutumnWoodland · Rainforest · Savanna | russet boulders/piles |
| `red_rock` | 7 | red canyon sandstone | `DESERT_RED` | — | SunbakedDesert · Savanna badlands | red mesas/boulders |
| `sand_beige` | 7 | pale sandy stone | `DESERT_DARK` | — | SunlitSavanna · SunbakedDesert | pale dune-edge stones (distinct from `sandstone`) |
| `sandstone` | 7 | stratified golden sandstone | `DESERT_MAIN` | — | SunbakedDesert | slabs, hoodoos, arches, strata stacks (rows 2–4) |
| `limestone` | 7 | pale karst limestone | `COASTAL_MAIN` | — | Coastal · Savanna · marsh fringes | sea stacks, ledges, pale piles |
| `basalt` | 7 | dark volcanic basalt | `BASALT` | — | HighlandRock · Coastal volcanic · Marsh | dark boulders/columns |
| `lava` | 14 | basalt with glowing cracks | `BASALT` | `LAVA_GLOW` | **Special** (volcanic vents, cursed ground) | rare landmark only — never ordinary scatter |
| `obsidian` | 7 | black glassy stone | `LAVA_CHAR` | — | **Special** / volcanic / dark caves | rare landmark, high contrast |
| `slate` | 7 | blue-gray slate | `TAIGA_MAIN` | — | BorealTaiga · HighlandRock · Coastal | slate slabs, shoreline ledges |
| `granite` | 7 | speckled granite | `HIGHLAND_MAIN` | — | HighlandRock · SnowyAlpine | tors, ridges, big formations |
| `glacier_teal` | 7 | pale glacial teal stone | `ALPINE_ALT` | — | SnowyAlpine · BorealTaiga river rocks | pale cold boulders |
| `ice` | 14 | glacial blue ice ramp | `CRYSTAL_SAPPHIRE` (gem) | — | SnowyAlpine ice fields · **Special** | ice spires/formations, not standard rock scatter |
| `snowy` | 14 | snow-capped gray rock | `ALPINE_MAIN` | `SNOW_CAP` | SnowyAlpine · Taiga peaks | alpine boulders & snow shelves |
| `marble` | 14 | white veined marble | `COASTAL_MAIN` (option `CRYSTAL_QUARTZ`) | — | Ruins/temples, **Special**, Coastal landmarks | landmark stone, not wild scatter |
| `purple` | 7 | violet arcane stone | `HOST_DARK` | — | **Special** · Rainforest mystical | magical/cursed landmarks |
| `amethyst` | 7 | amethyst purple ramp | `CRYSTAL_AMETHYST` (gem) | — | **Special** crystal deposits | pairs with R3 `crystal_amethyst` |
| `gold_vein` | 14 | rock with gold veins/nuggets | `HOST_DARK` | `ORE_GOLD` | **Special** ore outcrops | mining/resource nodes; pairs with R3 `ore_gold_outcrop` |
| `mossy` | 14 | moss-covered gray rock | `MEADOW_MAIN` | `MOSS_MEADOW` (swap per biome: `MOSS_TAIGA` / `MOSS_JUNGLE` / `MOSS_MARSH`) | EmeraldMeadow · Rainforest · Taiga · Marsh | mossy boulders/clusters |

Each sheet's full source ramp (dark → light) is in the pilot script (`YAVUZ_MAP`,
`FEATURE_COLORS`); e.g. `gray` = `#26233c #323146 #57566b #8a889b #bcbac4 #ece8eb #f6eee1`.

### 3.3 Style-fit measurements

- **Size fit vs R3 windows** (normalised bbox = art + 1 px outline/side + 4 contact rows):
  - at **1:1**: 334/1000 fit a class — giant 228, boulder 40, outcrop 27, spire 39; 666 overflow.
    Rows are mixed: row 0 fits boulder/outcrop/spire, rows 1–4 mostly giant; rows 2–4 medians
    (125×90, 108×99, 118×100) sit at/above our giant median (114×92) with tails to 175×157.
  - at **50 % smart 2×2 downsample** (darkest pixel per block, like the explorer downsample):
    328/1000 fit — outcrop 186, boulder 81, small 27, spire 23, pebble 11; 672 still outside
    because the pack's size range is broad. Select by measured bbox, not by row.
- **Projection:** isometric 2:1 shapes (cubes, tables, column rows, dolmens) tilt against our
  square 16 px grid; natural boulder rows 0–2 are the most forgiving.
- **Detail density:** 7 source tones + 1 px speckle chips → after quantile mapping to our 6-tone
  ramp the palette matches, but the micro-texture still reads busier than R3's flat planes at
  1×. A flatten/despeckle pass (merge like-tone clusters, drop isolated flecks, optionally
  re-cut 2–3 big planes) is needed for a true match.
- **Outline & shadow:** fixed by the pilot recipe — 1 px R3 umber ring added, baked alpha-89
  shadow dropped, R3 3-step contact band added (see §5).
- **Water/pairing:** the pack has no moss/snow-free variants for every shape; the mossy/snowy
  sheets are the dressed versions, so treat them as separate colourways.

### 3.4 Verdict & permitted uses

1. **Curated giant/special landmarks (recommended)** — pick cells whose normalised bbox fits
   our giant window (92–125×74–121) or whose archetype we lack: dolmen/arch (r3c7, r4c6),
   column rows (r3c6), standing-stone rings (r3c1), cairns (r3c2, r4c9), mushroom/hoodoo
   (r3c3), layered slab stacks (r4c3), natural spire fans (r4c4, r4c5). Normalise with the pilot
   recipe; prefer basalt, limestone, sandstone, slate, granite, marble, snowy, mossy, lava,
   gold_vein for Special/Highland/Desert/Coastal landmarks.
2. **50 % downsample set + despeckle retouch** — if more boulder/outcrop variety is wanted
   beyond Klyssilla and R3; the pilot 50 % result shows the right sizes but needs cleanup.
3. **Shape/archetype reference only** — for adding new R3-style formations (thin spires, stone
   circles, dolmens, hoodoo caps) by redrawing in the R3 generator; no pixel copying needed.

Not recommended: importing rows 2–4 wholesale at 1:1 (too big, iso read, baked shadows unless
converted), or using the pack as ordinary scatter without selection.

---

## 4. Where & how to use — cheat sheets

### 4.1 Per biome (9 biomes + Coastal + Special)

| Place | Klyssilla colourways | Yavuz types | Roles / notes |
|---|---|---|---|
| **EmeraldMeadow** | warm light gray; moss green light; dark brown | gray, mossy, granite, limestone | pebble scatter → small stones → boulder pile (53×50); mossy caps; avoid desert reds/ice |
| **AutumnWoodland** | rosy tan; dark brown; terracotta red; light olive | brown, granite, sandstone, mossy | warm russet/ochre stones, leaf-red piles; avoid snowy/ice |
| **BorealTaiga** | dark warm gray; slate blue light/dark; moss green dark | slate, dark_gray, basalt, glacier_teal, mossy | cool damp stone, river ledges (B), mossy boulders |
| **SnowyAlpine** | white; light gray; slate blue light | snowy, ice, glacier_teal, granite | white/snow-capped boulders; ice formations as rare spires/giants; no moss |
| **GloamfenMarsh** | dark warm gray; dark olive; moss green dark | dark_gray, basalt, mossy, obsidian (rare) | low dark damp stones, half-sunk piles |
| **SunlitSavanna** | light olive; rosy tan; rust orange | sand_beige, sandstone, limestone, brown | warm ochre stones, dry grass-edge boulders |
| **SunbakedDesert** | rust orange; dark rust; light olive; dark red | sandstone, red_rock, sand_beige, limestone | slabs/hoodoos/arches (r2–r4), strata stacks; no moss/snow |
| **Rainforest** | moss green light/dark; dark warm gray; slate blue dark | mossy, dark_gray, brown, purple (rare) | moss-covered piles, deep-green stones |
| **HighlandRock** | slate blue light/dark; light gray; dark warm gray | granite, slate, basalt, limestone | big tors/formations (Yavuz r3–r4), pools of boulders |
| **Coastal** (shore rocks) | light gray; white; slate blue light; dark warm gray (B ledges) | basalt, limestone, slate, glacier_teal | extra shore ledges/boulders; strip cyan rims; R3 `coastal_rock_sprite` stays the backbone |
| **Special** (ores/crystals/landmarks) | — (too plain) | gold_vein, lava, amethyst, ice, marble, purple, obsidian, basalt | gold → ore outcrop; lava → volcanic vent; amethyst/ice → crystal clusters; marble/purple/obsidian → landmarks/ruins |

### 4.2 Per role

- **Pebbles / micro-scatter (walk-through):** Klyssilla A's 8 tiny pebbles per colourway
  (5–14 px) — new micro-grain for paths, banks, camp edges. R3 pebbles remain the primary class.
- **Small rocks (walk-through):** Klyssilla stones 12×18 / 16×20 and cluster 24×25; Yavuz row 0
  cells only if they fit after 50 % or are used as deco.
- **Boulders (solid):** **Klyssilla big pile 53×50** (best direct match, normalised 55×56);
  Yavuz row 0–1 selected cells (1:1 fits boulder window 40 cells; 50 % fits 81).
- **Outcrops:** Klyssilla clusters 32×31 / 31×30 (small end; normalised 33×36); Yavuz row 2
  clusters (50 % → 186 cells fit outcrop); R3 `outcrop_*` for the 61–79 px class.
- **Spires:** R3 already covers 38–61×66–99; Yavuz r0c3 thin shard is 20–30×65–77 (a small
  standing stone, not a spire class fit), r3c3/c4/r4c4/r4c5 spire/fan shapes are good R3
  redraw references.
- **Giants (solid):** **Yavuz rows 2–4** are the natural giant library — pick measured cells
  inside 92–125×74–121 (228 fit at 1:1) from basalt/limestone/sandstone/slate/granite/marble/
  snowy/mossy; landmark archetypes (dolmen, arch, columns, cairn, mushroom cap, slab stack, fan).
  Klyssilla has no giant.
- **Coastal / shoreline:** Klyssilla B water ledges (57×23, 48×26) after stripping the cyan rim;
  Yavuz basalt/limestone/slate ledges; keep R3 coastal pool for tidepools/barnacles/whalebacks.
- **Special / ore / crystal:** Yavuz `gold_vein` → ore (mining node), `lava` → volcanic vent,
  `amethyst` / `ice` → crystal clusters, `marble` → ruin plinths, `purple` / `obsidian` →
  arcane/dark landmarks; pair with R3 `ore_*`, `crystal_*`, `landmark_*`.

### 4.3 Placement rules (to stay coherent)

- **World grid:** 16 px cells; Klyssilla's 32 px tile grid is only a source-layout grid (2×2
  cells). Do not align scatter to 32 px — anchor each normalised sprite bottom-centre on a
  16 px cell like R3 (`base_offset_y = 4`).
- **Collision:** solid = boulder/outcrop/spire/giant only; pebbles and small stay walk-through.
  The runtime measures footprints from the opaque bottom 4 rows above the base line
  (`rock_footprints`), so keep the base line clean (no stray pebbles floating below).
- **Shadow:** only the R3 contact band; never bake directional shadows (world shadow mask does
  it with the live sun/moon).
- **Water:** no cyan rims; let the water shader/foam handle shoreline contact. Don't place
  Yavuz/Klyssilla rocks inside the wading band without checking the waterline split.
- **Dithering:** the packs are flat-shaded; keep rock fills stepped, no dither/gradient added
  (dither stays a water-band toggle in our pipeline).
- **Density:** vary sizes within a cluster (a boulder + 2 small + pebbles); don't line up the
  same colourway twice in a row; keep 1:1 and 3× checks.

---

## 5. Style-match recipe (proven by the pilot)

`tools/rock_import/normalize_pilot.py` is a research-only normaliser that reads the two packs
from disk and writes matched sprites + boards into `target/rock_previews/`. Steps:

1. **Slice.** Klyssilla: per colourway, land A strip (160×64) → 14 connected sprites by opaque
   bbox (cyan/water pixels excluded). Yavuz: 192×192 cell → solid = alpha 255; drop alpha-89
   baked shadow; tight bbox.
2. **Tone map.** Collect the unique opaque source tones, sort by luminance, and quantile-map
   onto the target R3 ramp tones: `j = round(i·(m-1)/(n-1))` with `m` = 6 (StoneRamp/GemRamp)
   or 4 (DressRamp). Multi-material sheets split tones first (pilot has explicit colour sets
   for mossy / snowy / lava / gold_vein).
3. **Outline ring.** Add a 1 px 4-neighbour ring around the solid silhouette in the target
   ramp's `outline` (the R3 `_ol()` warm-umber family, `#281c0d` anchor). The source's own dark
   rim becomes crevice/deep tone.
4. **Contact shadow.** Append the exact R3 band (`r3_engine.finalize_r3` numbers): 4 rows
   below the art, footprint from the bottom 4 art rows, `rx = min(fspan·0.50+1.1, W/2−0.25)`,
   `D = ((x−fcx)/rx)² + (0.88·(y−(h−0.15))/(bo+0.55))²`, alpha 122 (D≤0.36) / 78 (≤0.68) /
   42 (≤1.0), RGB `(12,18,28)` on transparent pixels only.
5. **Anchor.** Tight crop; `base_offset_y = 4`; base line = last art row.
6. **QA gate (pilot: 0 problems).** Opaque alpha only 255; soft pixels exactly RGB `(12,18,28)`
   with alpha ∈ {42,78,122}; every opaque colour ∈ target ramp tones + outline (+ feature ramp);
   tight crop; deterministic.
7. **Yavuz scale policy.** Measure the normalised bbox against R3 class windows before choosing
   a sprite (cell rows mix sizes). Options: keep 1:1 for giant-window cells; 50 % smart 2×2
   (darkest-in-block, like the explorer's downsample) for boulder/outcrop; or use as redraw
   reference. For a true R3 look add a despeckle/flatten retouch pass afterwards.

### 5.1 What the pilot demonstrated

- **Klyssilla → R3 look works at 1×**: matched sprites (on the real biome ground swatches) read
  as the same stone family as R3 natives — same value range, umber outline, flat contact band.
  The 53×50 pile + 32×31 cluster fit our boulder/small windows directly. Residual difference:
  Klyssilla is rounder/softer and has fewer silhouettes; its highlights sit in slightly larger
  patches than R3's crisp facets.
- **Yavuz → R3 palette works**: all 20 material types map cleanly (0 QA problems); the snow/
  moss/lava/gold sheets combine stone + feature ramps correctly. Residual differences remain
  from the pack itself: isometric blocky shapes, micro-speckle density, and size (1:1 mostly
  giant+; 50 % fits boulder/outcrop but needs despeckle for R3 flat planes).
- **Not done:** no runtime integration, no asset editing under `assets/`, no changes to
  `art-direction.md` / manifest / Rust code.

### 5.2 Preview boards (in `target/rock_previews/`)

| File | Shows |
|---|---|
| `rocks_klyssilla_colourway_map.png` | 16 Klyssilla colourways: original big pile vs normalised, on biome ground, with target ramp + biome labels |
| `rocks_style_match_klyssilla_3x.png` | 3× side-by-side: Klyssilla original → matched → R3 native (Meadow, Rainforest, Desert, SnowyAlpine) |
| `rocks_yavuz_type_map.png` | 20 Yavuz material types: sample cell in original colour + target R3 ramp / biome |
| `rocks_yavuz_archetype_rows.png` | Annotated gray sheet: 5 rows (r0c0…r4c9) with archetype row labels |
| `rocks_style_match_yavuz_2x.png` | 2× side-by-side: original (with baked shadow) → matched 1:1 → matched 50 % smart → R3 native (8 representative types) |
| `import_pilot/` | All matched pilot sprites (`k_*`, `yavuz_*`), `pilot_report.json` (QA + sizes) |

---

## 6. Integration plan (if adopted)

Nothing below is implemented yet; it lists the exact touch points when approved.

1. **Assets.** Add a `tools/rock_import/` build step (promote `normalize_pilot.py` to a real
   generator) writing normalised PNGs + atlas. For Klyssilla keep the raw download **outside**
   the repo (terms: no redistribution) and ship only normalised sprites + a terms note; Yavuz
   is CC0 (raw optional).
2. **Atlas + manifest.** Either extend `assets/rocks/rock_atlas.png` via
   `tools/rock_gen/build_rock_library.py` (add imported entries + `source`/licence fields) or add
   a second `assets/rocks/imported_atlas.png` with its own `rock_import_data.rs`. Manifest
   `art_license` (currently "project-owned, 100% original procedural pixel art") and
   [`docs/art-direction.md`](art-direction.md) provenance must be updated to name
   Klyssilla (terms) and/or Yavuz (CC0).
3. **Lookup wiring.** Keep `PropKind::Rock::variant_count() = 20` and
   `ROCK_SCATTER_SLOTS` (or swap slots' class/index to imported pools);
   `src/terrain/rock_atlas.rs` (`rock_sprite_for`, `rock_by_biome_and_class`,
   `coastal_rock_sprite`, `special_rock_sprite`); `crates/terrain_smooth/src/props.rs`
   `ROCK_VARIANT_HALF_WIDTH` + `ROCK_PEBBLE_VARIANTS` / `ROCK_SMALL_VARIANTS` must follow any
   slot change (tests assert class/pebble mapping); `src/terrain/art.rs` routes `PropKind::Rock`
   to `rock_atlas::rock_sprite_for`.
4. **Suggested first slice (cheap, high value):** Klyssilla land A → R3 ramps for the
   grassy/warm/cool/dark colourways (Meadow, Autumn, Savanna, Desert, Rainforest, Taiga,
   Marsh, Highland, Alpine, Coastal) as extra `small`/`boulder` scatter + pebble micro-detail;
   plus Yavuz curated giant set (measured giant-window cells) for `Special`/`Highland`/
   `Desert`/`Coastal` landmarks. Re-run the pilot QA gate, then `cargo test -p terrain_engine`
   and `cargo test -p terrain_smooth --release --lib`, and render `terrain_preview` /
   `player_sheet`-style decks to inspect at 1×/3×.
5. **Open rule conflict:** the project's current standing direction is "only project-owned
   assets"; these packs are third-party. Adopting them is a scope change that must be recorded
   in `art-direction.md`, the rock manifest and the licence notes (Yavuz CC0; Klyssilla
   personal/commercial, modify OK, no redistribution).

---

## 7. Sources (fetched 2026-12-28)

- Klyssilla, *Rocks – Asset Pack (32x32)* — <https://klyssilla.itch.io/rocks-asset-pack-32x32>
  (free; 32×32; 300+ rocks; water-border versions; terms as quoted in §2).
- Yavuz, *Isometric Rock Pack – 1000 Unique Pixel Art Rocks* —
  <https://arsden.itch.io/isometric-rock-pack-1000-unique-pixel-art-rocks> and
  <https://arsden.itch.io/isometric-rock-pack-1000-unique-pixel-art-rocks/purchase>
  (free; `Rock Rock Rock.zip` 3.6 MB; page text "ALL FREE <3 CC0"; "No AI" tag).
- Project contract: [`docs/art-direction.md`](art-direction.md) v4.1; R3 rock pipeline:
  [`tools/rock_gen/README.md`](../tools/rock_gen/README.md), `tools/rock_gen/r3_palettes.py`,
  `tools/rock_gen/r3_engine.py` (`finalize_r3`), `src/terrain/rock_atlas.rs`,
  `crates/terrain_smooth/src/props.rs`.


---

## 8. Integration result (2026-12-28, adopted)

Everything in §6 was implemented as a dedicated imported library that sits beside the R3 atlas
and keeps it intact (R3 roster/tests unchanged).

### 8.1 Files

| path | what |
|---|---|
| `tools/rock_import/build_imported_library.py` | deterministic builder (imports palette/shadow helpers from `normalize_pilot.py`); QA gate + atlas pack + manifest + Rust data + boards |
| `assets/rocks/imported_atlas.png` | 1024×780, 2 px padding, **188 sprites** (~163 KB) — final trimmed calm build |
| `assets/rocks/imported_manifest.json` | provenance, licences, counts, QA, entries, scatter table |
| `src/terrain/rock_import_data.rs` | generated `IMPORTED_ROCK_ENTRIES` + `IMPORTED_SCATTER` + atlas consts |
| `src/terrain/rock_import.rs` | embedded atlas loader + lookups (`scatter_override`, `water_rock_sprite`, `special_sprite`, `coastal_sprite`) + tests |
| `src/terrain/rock_atlas.rs` | `rock_sprite_for` consults `rock_import::scatter_override` first; `special_rock_sprite` / `coastal_rock_sprite` mix the imported pools |
| `src/smooth_terrain/world_life.rs` | `emit_water_rock` uses `water_rock_source` (imported bank first, procedural fallback); shore-stone scatter uses `shore_stone_source` likewise |
| `target/rock_previews/rocks_import_biome_scatter_2x.png` | board: imported scatter sprites per biome on R3 ground swatches |
| `target/rock_previews/rocks_import_water_2x.png` | board: per-scene in-water rocks and shore stones |

### 8.2 Land scatter overrides (76 overrides across the 9 biomes — final)

The 20-slot `PropKind::Rock` scatter is unchanged in contract; selected slots return an
imported sprite for that biome, all other slots keep the R3 sprite:

| slot class (variants) | imported override |
|---|---|
| pebble `v1/v4/v8/v11/v15` | **none — R3 pebbles stay** (the packs' tiny 5–14 px pebble bits read as flat 2D rings/tiles in the 3/4 world) |
| small `v3`, `v10`, `v14` | Klyssilla stone pair (v3 primary, v14 secondary) and cluster (v10) — **v14 replaces the old round R3 smooth small rock** |
| boulder `v5`, `v17` | Klyssilla big pile in the biome primary / secondary colourway (53×50 → 53×54) — **v17 replaces the old round R3 smooth boulder** |
| boulder `v13`, `v19` | curated Yavuz 1:1 boulder cells (fitted to the boulder window) — **v19 replaces the old round R3 eroded twin boulder** |
| outcrop `v12` | curated Yavuz row-2 cluster at 50 % smart 2×2 downsample (fitted to the outcrop window) |
| giant `v18` | curated Yavuz 1:1 formation in BorealTaiga (glacier_teal r3c7 dolmen), SnowyAlpine (snowy r3c7 dolmen), SunbakedDesert (sandstone r3c7 dolmen), HighlandRock (basalt r3c6 column row); other biomes keep the R3 giant (EmeraldMeadow keeps the R3 giant arch the footprint test expects) |

Per-biome Klyssilla colourways: Meadow (warm light gray + dark brown → `MEADOW_MAIN`/`MEADOW_ALT`),
Autumn (rosy tan + dark brown), Taiga (slate blue light + dark warm gray), SnowyAlpine (white +
slate blue light), Marsh (dark olive + dark warm gray), Savanna (light olive + rosy tan),
Desert (rust + dark rust), Rainforest (moss green light + dark), Highland (slate blue light + dark).
Yavuz cells: Meadow gray r0c4 boulder / gray r2c0 outcrop; Autumn sandstone r0c9 / brown r2c0;
Taiga slate r0c1 / slate r2c0; Alpine snowy r0c0 / snowy r2c1; Marsh dark_gray r0c0 / mossy r2c3;
Savanna sand_beige r0c8 / sand_beige r2c0; Desert red_rock r0c0 / sandstone r2c0;
Rainforest dark_gray r0c4 / mossy r2c3; Highland granite r0c1 / granite r2c0. Every cell was
measured against the R3 class windows; tiles fit.

### 8.3 Rocks for water (final)

- **In-water rocks** (`world_life::emit_water_rock` → `water_rock_source`): scene-keyed imported
  bank for medium/large rocks, procedural `render_water_rock_sprite` fallback. Banks exist for
  `Beach` (also used by `Ocean`), `Pond`, `Cenote`, `River`, `Swamp`, each with 2–3
  colourway/ramp combos:
  - `width_px ≤ 16` → **procedural fallback** (small riffle/plunge/coast stones stay project art —
    the imported 12–18 px bits read as flat tile pebbles);
  - `17 ≤ width_px ≤ 22` → `water_cluster` (stone pair 30×24, cluster 24×29) — ponds, cenotes, swamps;
  - `width_px > 22` → `water_big` (clusters ~32–34×35–37, B-layout ledges 59×29 / 50×32) — river pools.
  The source's cyan `#47c9c7` water rim is stripped; the existing `submerge_water_rock` pass
  cuts the waterline, tints submerged rows, and draws the broken foam collar/wake with the
  game's own water palette, so the rocks sit in the live PDE water correctly.
- **Shore stones** (`scatter_shore_stones`): **reverted to the procedural**
  `render_shore_stone_sprite` (project art). The imported shore pebbles/stones looked like dark
  2D rings and a flat two-rock pair pasted on the sand (user screenshot feedback).
- **Coastal pool** (`coastal_rock_sprite`): 23 R3 coastal sprites + 18 imported Klyssilla
  B-layout ledges/clusters/stones in `COASTAL_GRANITE`, `COASTAL_MAIN`, `COASTAL_WET`.
- **Special pool** (`special_rock_sprite`): 18 R3 specials + 16 imported Yavuz formations
  (gold_vein, lava, amethyst, ice, marble, purple, obsidian, basalt, granite).

### 8.4 Verification

- Generator QA (final build): 188 entries, 76 scatter overrides, 0 problems (alpha 0/255 + shadow 42/78/122, soft RGB 12,18,28,
  transparent RGB zero, opaque colours subset of target ramp + outline, opaque art never in the
  shadow band, contact row populated); deterministic output (rerun identical).
- `cargo test -p pixel_water_sim --lib` → 262 passed, 3 failed, and the 3 failures are
  pre-existing WIP in unrelated water-life code (lily colonies 0 in seed-7 lakes, emergent
  reeds flaky, swamp duckweed highlight); verified the lily test fails identically with the
  imported water rocks reverted. All rock art, rock atlas, rock import and prop-art tests pass
  (`rock_` selection: 11/11).
- `cargo check --bins` clean.

### 8.5 Notes / residual

- Yavuz 1:1 giants and 50 % outcrops still carry the pack's denser micro-facets; they read as a
  slightly busier cousin of R3 next to the smooth Klyssilla pieces. If unwanted, reduce the
  override list in `build_imported_library.py::YAVUZ_BIOME` and rebuild.
- R3's own pebbles/small/boulders/outcrops/spires remain in the other slots, so the world mixes
  R3 + Klyssilla + curated Yavuz.
- Licence note: the Klyssilla raw sheet is read from Downloads and never committed; only
  normalised sprites are embedded (terms recorded in `imported_manifest.json`).


### 8.6 Rework after feedback — the calm pass (2026-12-28, superseded by §8.7)

After the first integration the user reported the imported rocks read **too bold and did not go
well with the world**. The first pass had added an extra 1 px outline ring on top of the source's
own dark rim (2–3 px dark silhouette), stretched every sprite across the full R3 ramp (bright `hi`
tops + `crevice` shadows + dark interior outline networks), and left Yavuz's micro-contrast intact.
All 318 imported sprites were re-normalised with the **calm recipe**:

1. **No extra ring** — the source's own silhouette rim is recoloured in place to a slightly
   softened warm-umber outline (`mix(ramp.outline, ramp.deep, 0.38)`), so the silhouette is a
   single quiet 1 px line instead of a 2–3 px black edge. Sprites are 2 px smaller each way.
2. **3-tone body instead of full-ramp quantile** — source stone tones are sorted by luminance and
   collapsed by rank: bottom 48 % → `shadow`, middle 34 % → `mid`, top 18 % → `lit`. No `hi`
   highlight slabs, no `crevice` pits, and the source's own interior outline pixels land on
   `shadow` (quiet occlusion seams, matching the art-direction rule "interior overlaps are
   separated by occlusion seams … never by outlining every ball").
3. **Feature/gem ramps unchanged** — moss/snow/lava/gold/ore accent tones keep the full Dress/
   Gem mapping; ice/amethyst gem targets keep the vivid full quantile map, so reward/special
   rocks still pop deliberately while ordinary rock scatter stays quiet.
4. **Water, shore, coastal, special pools** all regenerated through the same calm path (so the
   cyan-stripped in-water stones/clusters/ledges, shore pebbles/stones and special formations
   match the land rocks).
5. QA re-run: 318 entries, 0 problems; deterministic rebuild identical; `rock_` tests 11/11;
   release `terrain_preview` re-rendered (`rocks_import_world_seed7/42_2x.png`), and the
   per-biome / water / type boards re-rendered.

Trade-off: the calm pass deliberately flattens the imported rocks toward the muted world tone
(3 flat tones + soft rim). They are quieter than the source art and slightly less detailed than
R3's own faceted rocks; if any single family still reads too strong in play, the mapping live in
`build_imported_library.py::calm_map / soft_outline`, and the per-biome override list is
`YAVUZ_BIOME` / `BIOME_KL`.


### 8.7 Second rework — pebbles/shore reverted & 3/4 value-band pass (final, 2026-12-28)

User screenshots of the beach showed the imported **shore pebble clusters** (tiny Klyssilla pebble
bits from the `Beach` shore bank, 3–5 per cluster) and the coarse two-rock shore "pair": dark
blue-gray donut-like pebbles with black rims, reading as **flat 2D sprites pasted on the sand
rather than 3/4 top-down art**. Root cause: Klyssilla's tiny 5–14 px pebble bits and the 3-tone
flattening (previous calm pass) left almost nothing but outline + one flat tone, and the
procedural shore-stone cluster placement around them magnified the tile look.

Final state:

1. **Pebbles, shore stones and small riffle stones are project art again.** Removed the
   Klyssilla gravel-group pebble scatter overrides (`v4`, `v11` — now R3 pebbles), removed the
   whole imported `shore` bank and `shore_stone_sprite` hook (shore stones use
   `render_shore_stone_sprite`), removed `water_small` (riffle/plunge/coast small stones fall
   back to `render_water_rock_sprite`). Only medium/large imported rocks remain (≥ 24 px wide
   for water; small pair/cluster 24–30 px wide on land).
2. **Dimensional value-band mapping instead of flat 3-tone.** All remaining 170 imported sprites
   (Klyssilla land pair/clusters/piles, Yavuz boulders/outcrops/giants/specials, water
   clusters/ledges, coastal ledges) are mapped by rescaling source tone luminance into the
   20th–90th percentile **interior** luminance band of the biome's own R3 rocks and snapping to
   the nearest R3 ramp tone → 3–5 tones that preserve the source's dark front/base faces and lit
   tops (readable 3/4 top-down volume) while staying inside the R3 value range (no `hi` slabs,
   no `crevice` pits; interior outline pixels land on deep/shadow → quiet occlusion seams).
3. **Soft in-place 1 px rim** retained (no extra outline ring).
4. Atlas shrunk to **1024×704, 170 sprites** (~151 KB); 58 scatter overrides; QA 0 problems;
   deterministic rebuild identical; `rock_` tests 11/11; release `terrain_preview` re-rendered
   (seed 7/42) and the beach now shows the original procedural shore stones + R3 pebbles again.


### 8.8 Third rework — the old round (smooth/eroded) project boulders replaced (final, 2026-12-28)

The user asked to replace the game's earlier round boulder sprites (the project's R1.2
`_smooth` / `_eroded` cel-banded family in the `PropKind::Rock` scatter). The R3 atlas itself is
kept untouched (its roster/API and 266-entry tests remain), but **world scatter no longer uses
the round family**:

| scatter slot | old R3 sprite | now |
|---|---|---|
| small `v14` | `rock_<biome>_small_smooth` (round) | Klyssilla secondary stone pair `imp_<biome>_pair_alt` |
| boulder `v17` | `rock_<biome>_boulder_smooth` | Klyssilla secondary pile (already imported since §8.7) |
| boulder `v19` | `rock_<biome>_boulder_eroded` | second curated Yavuz 1:1 boulder `imp_<biome>_yavuz_boulder2` |
| pebble `v15` | `rock_<biome>_pebble_smooth` | guarded in `rock_atlas::rock_sprite_for`: any remaining smooth hit (v15, wrapped variants ≥ 20) falls back to a faceted R3 sprite of the same class |

`YAVUZ_BIOME` grew a `boulder2` cell per biome (Meadow gray r0c5, Autumn granite r0c1, Taiga
dark_gray r0c4, SnowyAlpine glacier_teal r0c0, Marsh basalt r0c0, Savanna limestone r0c0,
Desert limestone r0c6, Rainforest dark_gray r0c0, Highland slate r0c1; all measured inside the
boulder window). New test `scatter_never_shows_the_old_round_smooth_sprites` checks that none of
the 20 scatter variants (and wrapped variants 20–39) return any of the biome's smooth pebble /
small / boulder / eroded / whaleback sprites. Atlas: **1024×780, 188 sprites** (~163 KB),
**76 scatter overrides**; QA 0 problems; deterministic; rock tests 12/12.
