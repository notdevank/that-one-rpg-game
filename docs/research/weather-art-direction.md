# Weather Art Direction — Research & Implementation Brief

Status: **research report / proposal** (2026-12-28). Written for the weather lane; **no source files were
modified**. Values below marked *suggested* are starting points for tuning, not contracts. The art
contract itself remains `docs/art-direction.md` (1 px warm-umber outlines, crisp faceted planes, 3/4
top-down, 480×270 virtual pixels, world-anchored Bayer dithering, clean cel bands).

Inspected locally (all read-only): `docs/art-direction.md`, `docs/painterly-style-brief.md`,
`src/smooth_terrain/runtime.rs` (view/zoom constants), `src/smooth_terrain/shaders/atmosphere.wesl`,
`src/night_tint.wesl`, `src/smooth_terrain/sky.rs`, `src/smooth_terrain/shader_fx.rs`,
`src/smooth_terrain/shaders/cloud_shadow.wesl`, `src/smooth_terrain/shaders/foliage_sway.wesl`,
`src/smooth_terrain/fx.rs`, `src/smooth_terrain/relief.rs`, `src/sky_pass.rs`, `src/water_world.rs`,
`README.md` (HDR/bloom section).

---

## 0. Art-direction contract for weather (TL;DR)

1. **Weather is a world state, not a particle overlay.** Every state composes five voices:
   (a) sky/cloud + ambient grade, (b) ground state (wetness, puddles, snow cover), (c) dithered air
   veils / fog bands, (d) near-camera precipitation, (e) local light events (lightning pool, splashes,
   lantern catch). A state that only has (d) reads as a filter over the game.
2. **Use the game's own pixel primitives**: world-anchored 4×4 Bayer halftone (same matrix/phase as
   `atmosphere.wesl`/`cloud_shadow.wesl`), 4-level quantized alpha (0 / 0.25 / 0.5 / 0.75 × state
   weight), 1 px stair-stepped streaks, stepped snow cover, hard cel bands. No soft gradients, no blur
   veils, no full-screen desaturation filter (the project's grade/vignette is deliberately OFF by
   default).
3. **Cool with multiply, never with grey.** Rain/storm dimming is a blue-biased **linear multiply**
   (`#8FA9CC`/`#A8BDD6` direction) at low strength; this cuts red most, keeps green richness and warm
   highlights alive. Measured on the Meadow ramp: 0.18–0.25 strength = −9 % to −16 % luminance with
   saturation ~unchanged (HSV 0.69 → 0.68); grey multiply at the same alpha darkens *more* (−14 % to
   −20 %) and looks muddy. Warm-umber outlines (`#281C0D` = 40,28,13) barely move — ≈(37,26,12) at
   0.18 and ≈(36,25,12) at 0.25.
4. **Lightning flashes by midtone curve-lift, not additive white.** Use
   `c += gain * c * (1 - c) * flash_tint` in linear space (gain 0.35–0.7, `#BFCBFF`). Measured:
   the umber outline (40,28,13) stays ~(44–46, 31–34, 17–19), while additive 0.08 of the same tint
   flattens it to (71,69,82) and screen 0.25 to (107,111,138) — i.e. outlines turn blue-grey "washed".
   Additive/HDR is reserved for the bolt core and a small quantized ground light pool.
5. **Intensity = density, not opacity.** Drizzle → rain → downpour increases the number of streaks,
   shorter fog wavelength, more splashes — the per-element alpha stays 0.35–0.75 so rain never turns
   into a grey sheet. This is how `Pixel Weather FX`/Squall layers and Fields of Mistria's
   rain/storm/blizzard ladder read as distinct weather, not as a volume knob.
6. **World-anchored, never player-carrying.** Hash lanes and phases in world pixels (parallax 1.0 for
   leaves/puddles/fog/splashes, 0.92–1.0 for precipitation), wrap in world cells. This honors the
   project rule "no ambient motes follow the explorer" and avoids the camera-glued look. Stardew
   Valley's rain is likewise camera-compensated in world space (decompiled `Game1.cs`, see §2.1/§10).
7. **Weather lags and lingers.** Rain feeds `wetness`; standing water begins only after ~60 % wetness;
   snow cover grows in 4 stages; drying and melting are slower than wetting/accumulating. A clearance
   leaves a damp, reflective world for a while (evidence: Pixel Paw's rain breakdown §2.2).
8. **Layer order** (main 2D camera, world z; HUD is camera UI and always stays above):

   | z | content | weather use |
   |---|---|---|
   | 0.0 | terrain | — |
   | **0.05–0.10** | ground weather layer | wet multiply tint, snow-cover mask; below water so water stays untouched |
   | 0.15 | water overlay (`WATER_Z`) | rain-on-water rings are water-side decals/overlay, not this layer |
   | 1.0 | shadow composite | shadows still ground the scene under wet/snow |
   | 2.5+ | y-sorted props / explorer | puddles, splash decals and wet ground stay below them |
   | 4.3 | cloud shadow multiply (`CLOUD_Z`) | storm darkening extends this system |
   | **4.9** | fog / mist bands (new) | below night tint → auto night-tinted; below local lights and fireflies |
   | 5.0 | night tint (`NIGHT_Z`) | existing dusk→indigo overlay |
   | **5.2** | precipitation + lightning (new) | above night tint → shader self-grades by day/twilight/night |
   | 5.5 / 6.0 | atmosphere shade / additive local lights | fireflies 6.5; lightning ground pool joins this pass |
   | UI | HUD | never covered |

   If only one weather quad is affordable, put **all** of it at 5.2 and grade night manually; fog at
   4.9 is preferred so night tint and local lights treat it correctly.
9. **One wind for everything.** Reuse the foliage shader's wind azimuth `normalize(0.94, 0.34)`
   (world Y-up) and its 2-octave travelling gust field (`foliage_sway.wesl:116-138`). Rain slant,
   snow drift, leaf tumble, fog drift and grass lean must agree; a gust should be watchable as it
   bends the rain, then the trees a moment later (Pixel Paw's wind post is the model).
10. **Biome weather identities**, not one global filter: Alpine/Taiga snow, Marsh mist, Desert heat
    shimmer/dust devils, Autumn leaves, Meadow petals, Rainforest downpours, Coastal sea fog + gale,
    Savanna fluff, Highland grit. Use the existing `theme_palette` values (`fx.rs`) for chip/glint
    colors.
11. **Cozy-fantasy guardrail**: every weather keeps warm lights warm. Lanterns, glowcaps and
    campfires keep their pools; lightning adds cool light without removing warm contrast; snow uses
    pale blue/lilac shadows (never grey); storms may darken the sky but keep the scene's structure and
    the player silhouette legible at 1×.
12. **Accessibility**: lightning clusters obey the flash thresholds in §5.4 (≤3 flashes in any 2 s,
    full-screen change kept under ~10 % luminance, no red-dominant flash), and ship a
    "Reduce flashes" setting (screen flash off, local bolt + pool only). Flash citations in §5.4/§10.

---

## 1. What the existing pipeline gives weather (local audit)

| Existing piece | Where | Fact | How weather should use it |
|---|---|---|---|
| Virtual view | `src/smooth_terrain/runtime.rs:86-87` | 480×270 virtual pixels; zoom levels 0.5×/1×/1.5×/2× (`:95-101`) → world coverage 960×540 … 240×135 | All pixel sizes below are in 480×270 virtual px; weather must stay readable at both zoom extremes |
| Outline & palette | `docs/art-direction.md` | 1 px outline `#281C0D`; objects `[47,28,16]`, explorer `[52,34,24]`; crisp 3–5 tone ramps | Never brighten/flatten ink; flash = curve-lift, veils = dither (only a fraction of pixels veiled) |
| World-anchored Bayer | `src/smooth_terrain/shaders/atmosphere.wesl:46-71` | 4×4 ordered matrix; `wpx = floor(world_position.x), floor(-world_position.y)`; `quantize_dither` 6-band local pools | Reuse the exact matrix/phase for fog alpha steps, snow cover, wetness thresholds, splash masks |
| Multiply blend template | `src/smooth_terrain/shader_fx.rs:355-390` (`CloudShadowMaterial::specialize`) | Dst×Src multiply via pipeline blend; shader returns the factor | Copy for wet/storm/air-multiply overlay quads |
| Cloud system | `src/smooth_terrain/sky.rs:42-62`, `src/sky_pass.rs:62-63` | 512×288 cloud-shadow map, world-anchored via `map_origin`; default coverage **0.53**, cloud wind **(7.0, 2.5)**; sky pass re-renders at most 20 Hz; `CLOUD_Z 4.3` | Drive `SkyState.cloud_coverage`/wind for storms; darken the cloud overlay tint rather than adding a second cloud shadow system |
| Cloud tint | `src/smooth_terrain/shaders/cloud_shadow.wesl` | sRGB `#9EC2F0` → linear (0.342, 0.539, 0.871); quantized 4-level Bayer; multiply | Clear-day cloud tint; storm variant `#7E8EAB` (linear 0.209, 0.270, 0.407) |
| Night tint | `src/night_tint.wesl:37-46` | 3-stop dusk `#5C283E` → blue hour `#1C1E58` → night `#0A1038`; alpha `night*0.72 + tw*0.14`, cap 0.76; z 5.0 | Fog below it gets tinted for free; precipitation above it must self-grade (multiply its colors toward blue-hour/night values) |
| Atmosphere passes | `atmosphere.wesl`, `shader_fx.rs:73` | Shade pass at z 5.5 (grade OFF by default), additive local-light pass at 6.0; 6-band dithered pools + tiny HDR cores | Lightning = new transient pool in the additive pass; do not rely on the optional grade/vignette |
| HDR/bloom | `README.md:139` | Main camera HDR + KhronosPBRNeutral; Bloom threshold 1.02; painted terrain ≤1.0 | Keep bulk weather ≤1.0; only a tiny lightning core may exceed 1.0 (and even that is optional) |
| Wind | `foliage_sway.wesl:116-138`; `shader_fx.rs:490, 1546` | Wind vector `normalize(0.94, 0.34)` (world Y-up); gust noise scale 1/380; bands drift 110 world px/s; wave speeds 52–66 × species freq; `wind_strength` 0–3 (Y/M hotkeys), `wind_gust` sin 0.65±0.35 | Weather samples the same gust math and modulates the same `wind_strength`; rain slant follows the wind |
| FX palettes | `fx.rs:234+` | Per-biome `theme_palette`: dust triad, chips, glint, glow, streak, ring pair; water splash `[176,232,236]`/`[240,253,252]` | Blown leaves/petals/dust use these exact colors; water splashes stay biome-independent aqua |
| Ambient FX (unused) | `fx.rs:2093-2112` etc.; `docs/art-direction.md` | Biome ambient snow/mist/etc. exists but runtime "does not request it — no ambient motes follow the explorer" | Do not enable player-following ambience; replace it conceptually with world-anchored weather cells |
| Terrain relief view | `relief.rs:5-8, 222` | View texture: **R height, G gloss, B kind (0 ground, 2 rock/cliff), A elevated** | Snow "up-facing" mask, puddle placement on ground only, correct height projection for decals |
| Water | `src/smooth_terrain/water_world.rs:62`; `world_water.wesl` | Water z 0.15; filling/reflections/splashes already exist | Rain-on-water uses 1 px rings; no wet tint on water; exclude rain streaks from reflections if reflections ever switch on for weather |

There is **no weather system in the repo yet** (no rain/snow/fog/lightning code as of 2026-12-28 14:55);
`fx.rs` contains ambient flavors only and the runtime does not request them. This report is for the
upcoming implementation.

---

## 2. Craft research: what makes pixel weather read

### 2.1 Rain — resolution, streak length, slant, layers

- **Stardew Valley** (decompiled `Game1.cs`): 70 drops; 16×16 source frames on a 4-frame sheet drawn at
  4× scale (64 px on a 1280×720 view, i.e. a 320×180 art grid); frame tick 70 ms (≈14 fps); drops move
  `(-16…-8, +24…+32)` px per tick — a **down-left slant of ~18–27°**, 0.5–0.65 screen-heights/s; frame 0
  only advances on a 10 % roll (a natural fade-in); drops are **camera-compensated (world-anchored)**
  and wrapped at viewport edges; rain color is white (lime green for the green-rain event). Snow is a
  separate **tiled 64×64 screen tile** (16×16 source, 16 frames over 1200 ms, alpha 0.8) that is also
  camera-compensated and wrapped. Sources: [Game1.cs rain draw](https://github.com/Dannode36/StardewValleyDecompiled/blob/main/Stardew%20Valley/StardewValley/Game1.cs#L13949-L13956),
  [rain update loop](https://github.com/Dannode36/StardewValleyDecompiled/blob/main/Stardew%20Valley/StardewValley/Game1.cs#L6174-L6215),
  [snow draw](https://github.com/Dannode36/StardewValleyDecompiled/blob/main/Stardew%20Valley/StardewValley/Game1.cs#L13908-L13916),
  [camera compensation](https://github.com/Dannode36/StardewValleyDecompiled/blob/main/Stardew%20Valley/StardewValley/Game1.cs#L6709-L6735).
- **A Link to the Past** (SNES hardware analysis): rain is a single background overlay (`$9F`) on the
  subscreen, **halved and added** to BG2/sprites/backdrop (colour math `$72`), stepping its scroll
  through a 4-frame cycle: **+17 px vertical, +1 px horizontal every 4 frames** (near-vertical, ~3°,
  fast — about 1.1 screen-heights/s at 224 px). Fog overlays drift 1/8 px/frame; other overlays follow
  the camera at half or quarter step. Source: [frameadvance — colour math](https://frameadvance.net/techniques/color-math).
- **Squall weather pack**: rain is drawn in **2–4 depth layers** ("far drops are dimmer, slower and
  smaller"), overlays tile in X and Y and loop perfectly; pixel overlays use **max 8 colours, alpha only
  0/85/170/255**; fog uses ordered dither. Source: [Squall — Pangaman Studios](https://pangamanstudios.itch.io/squall-weather-fx).
- **Pixel Weather FX Vol.1**: front rain / back rain / downpour sheet, each in **3 wind slants**;
  top-down splash rings; puddles in 5 stages; weather table with 12 states and wind gusts that "pick
  the rain slant". Source: [Pixel Weather FX Vol.1 — YuzuKikaku](https://yuzukikaku.itch.io/pixel-weather-fx-vol1).
- **Pixel Paw Productions** (pixel-art city, Godot): each streak is **exactly 1 px wide on screen**; the
  shader draws only the pixel on the streak's line per row (or per column past 45°), so it never
  thickens; **brightest at the drop head, fading to a faint tail**; leans with wind, gale at ~45°.
  Splashes are scattered by hash at the rain's density rather than tied to individual drops (cheap, no
  particle budget). "A gust is something you should be able to watch travel": wind pulses rain
  amount 0.5×–1.5×. Source: [Pixel Art Rain That Soaks In](https://pixelpawproductions.com/devlog/pixel-art-rain-snow-weather/),
  [Simulating Wind](https://pixelpawproductions.com/devlog/pixel-art-wind-simulation/).
- **t3ssel8r** (pixel-art 3D): "Selling the atmosphere of rain is a matter of **layering together a bunch
  of individual effects**." Source: [Pixel Art Rain Shader](https://www.youtube.com/watch?v=ony4o3E0J20).
- **Pixor** craft guide (small-sprite scale): rain is short streaks **2–4 px**, pale blue, all slanted
  the same way, fast (most of the frame's height in 3–4 frames); snow is 1 px far / 1 px bright mid /
  2×2 near, "not too many — a flake every eight or ten pixels… double it for a blizzard", 12-frame
  loop at ~12 fps. Source: [How to make pixel art snow](https://pixor.art/learn/pixel-art-snow).
- **Terraria** ships three rain intensities (Light/Regular/Heavy), each dimming sunlight more, with
  increased cloud cover; Snow biomes get a Blizzard. Source: [Terraria Wiki — Rain](https://terraria.wiki.gg/wiki/Rain).
- **Fields of Mistria** treats weather as a first-class state ladder (Sunny / Breezy / Rain / Storm /
  Snow / Blizzard with blossom and leaf variants); storm = raindrops + lightning + thunder, blizzard =
  heavier snowfall; rain waters crops. Source: [Fields of Mistria Wiki — Weather](https://fieldsofmistria.wiki.gg/wiki/Weather).
- **The Minish Cap** confines its rain to the eastern summit of Mount Crenel, where the drops are
  hazards rather than decoration — regional weather can be gameplay, not only mood
  ([Touriantourist blog](https://touriantourist.blogspot.com/2024/06/echoes-of-wisdom-night-and-weather.html),
  [GameFAQs walkthrough](https://gamefaqs.gamespot.com/gba/920670-the-legend-of-zelda-the-minish-cap/faqs/63737)).

**Takeaway for us.** At 480×270, a Stardew-proportioned streak lands at ~8–11 virtual px (Stardew's
16 px art frames are drawn at 4× on a 720p screen, so a ~20–32 px screen streak maps to ~8–12 px on
our 270 px view at ×0.375), which agrees with the small-sprite rule of thumb (2–4 px streaks at
64–160 px art widths scales to 6–14 px at a 480 px view). Use three precipitation depths (far/mid/near)
with dimmer, slower, shorter far streaks; 1 px width always; 4-level quantized alpha; slant in the
foliage wind's direction; density carries intensity.

### 2.2 Wet ground, puddles, rings, splashes

- **Pixel Paw's staged wetting** (measured in their game): wetness takes ~40 s of full rain to go
  dry→soaked; standing water starts only after **60 %** wetness; drying takes longer (hours in-game,
  warm sun) and stops below freezing; puddles fill/drain slowly; **wet comes in steps** — scattered dark
  spots, then even damp darkening, then mirror — because at 640×360 "you can't paint a sheen on every
  surface and call it wet. It reads as plastic." Splashes in open ground are shader-scattered by hash;
  rings are **1 px wide, growing 3, 5, 7, 9 px across and breaking up, each frame held 2 ticks** so
  they don't strobe; splashes are never drawn under cover/roofs/ice/snow; a cover map (topmost surface
  height) keeps roofs dry; reflections exclude falling rain. Fog was tried three ways and **removed**
  because it "always read as big shapes sitting over the scene". Sources:
  [Pixel Art Rain That Soaks In](https://pixelpawproductions.com/devlog/pixel-art-rain-snow-weather/).
- **Puddle colour/read**: puddle shapes are irregular silhouettes; colour is **a slightly darker version
  of the ground colour plus a hint of blue** (or the reflected sky on clear days); reflections are
  lower saturation and lower brightness than the source; a darker puddle outline helps and is omitted
  when the whole surface is water in heavy rain. Source: [CLIP STUDIO TIPS — How to Draw Water Surfaces](https://tips.clip-studio.com/en-us/articles/11217).
  Wet surfaces generally read darker: [Carrie Lewis — How to Draw a Wet Street](https://carrie-lewis.com/how-to-draw-a-wet-street).
- **Project-native ring language**: player FX rings are dashed and expand through 3 stages
  20×6 → 28×8 → 36×10; water splash colors are `[176,232,236]` aqua and `[240,253,252]` foam
  (`docs/art-direction.md`, `fx.rs:2453-2457`). Rain rings should be tiny dashed 1 px rings in the same
  family, not solid circles.
- **A Link to the Past** uses one rain layer and colour math rather than dozens of wet-tile variants —
  cheap, legible, and proof that a strong state tint + a few decals beats thousands of particles.

**Takeaway for us.** Separate *wet tint* (full-view multiply, below water) from *discrete water*
(puddle decals + ring cells). Grow wetness in a staged, dithered way (spotty → even → soaked); start
puddles at ~60 % wetness; never draw wet/rings on water, roofs, solid props or cliff faces; use 4-frame
dashed rings stepped at ~8–10 fps (~90–120 ms per stage), never re-drawn at the 60 Hz refresh.

### 2.3 Snow — flake sizes, drift, accumulation, blue shadows

- **Pixor**: mostly single pixels; nearest few are 2×2 or a small cross (bigger reads as hail/stars);
  near flakes bigger/faster; each flake drifts sideways "a pixel left or right now and then, and not
  all the same way — snow that falls dead straight looks like rain"; 12 frames at ~12 fps; white + 3
  pale shades for the whole snow scene; shadows in pale blue or lilac, **never grey**; keep pure white
  for lit tops/flakes; **flakes over snow need a pale-blue rim** or they vanish; caps sit on
  up-facing surfaces, sides/undersides keep their own colours; drifts and footprints sell depth; fewer
  flakes and single pixels only when the character is small ([source](https://pixor.art/learn/pixel-art-snow)).
- **Stardew Valley**: falling snow is a tiled animated overlay (16 frames, alpha 0.8), while ground
  snow is a seasonal terrain/tile swap — accumulation is not a shader fade ([Game1.cs](https://github.com/Dannode36/StardewValleyDecompiled/blob/main/Stardew%20Valley/StardewValley/Game1.cs#L13908-L13916)).
- **Squall**: light snow, snow, blizzard in 2–4 depth layers; blizzard adds drifting snow haze; snow
  puffs are 6-frame one-shots; `0/85/170/255` alpha ([source](https://pangamanstudios.itch.io/squall-weather-fx)).
- **Pixel Weather FX**: front/back snow, blizzard sheet, snow puffs, **snow cover in 4 stages** and
  **snow caps on ledges in 4 depths with left/right ends**; puddles freeze below 0 °C and snow melts
  ([source](https://yuzukikaku.itch.io/pixel-weather-fx-vol1)).
- **Project palette seeds**: `fx.rs` SnowyAlpine palette is white `(255,255,255)` → `(216,236,252)` →
  `(168,206,240)` with blue rings `(156,198,240)`/`(110,154,208)`; existing ambient snow velocity was
  8–17 px/s down with −4…−12 px/s x and 3–6 px sway (ambient scale, not full weather).

**Takeaway for us.** Flakes 1×1 (most), 2×2/plus (near), rare 3-px cross; two or three speed classes;
gentle S-curve sway; white flakes get a `#BFD8F4` rim when over snow-covered ground. Snow cover grows
in 4 dither/step stages (not a linear fade) on up-facing ground; full cover at ~85 % max so the turf and
outline structure still read. Use a `temperature` state: >2 °C rain, 0–2 °C sleet, <0 °C snow (Pixel
Paw thresholds).

### 2.4 Fog and mist — bands, dither, slow drift

- **A Link to the Past**: fog is a background overlay on the subscreen **halved and added** to
  BG2/sprites/backdrop; it **drifts on its own by 1/8 px a frame** right and down while other overlays
  follow the camera at half/quarter step — i.e. fog moves slower than the world and is partly
  world-locked ([frameadvance](https://frameadvance.net/techniques/color-math)).
- **Eastward**: "intricate fog layers and sunlight beams" built with shader textures and lighting in a
  3D engine rendered as 2D — the fog is a layered lighting phenomenon, not a flat curtain
  ([Game Developer interview](https://www.gamedeveloper.com/art/eastward-s-creators-share-insights-on-making-pixel-art-adventures)).
- **Squall**: Light Fog (drifting) and Dense Fog (churning) are ordered-dithered overlays; the only
  overlay family using dither instead of the 4 alpha levels ([source](https://pangamanstudios.itch.io/squall-weather-fx)).
- **Pixel Paw removed fog** after three attempts — "a low haze, wisps drawn over the screen, then soft
  drifting puffs. It always read as big shapes sitting over the scene" ([source](https://pixelpawproductions.com/devlog/pixel-art-rain-snow-weather/)).
  That is the failure mode to design against.
- **Thinklab Moodlight**: 6 hand-built parallax scenes each painted in Day / Golden Hour / Rainy Night /
  Misty Dawn — evidence that "misty" is a whole-scene palette and depth treatment, not just an overlay
  ([source](https://thinklab.itch.io/thinklab-moodlight)).

**Takeaway for us.** Fog should be 2–3 **low-contrast, world-anchored, Bayer-dithered bands** (max
~0.18–0.22 per band), drifting 3–12 px/s, with different slow parallax by depth; a broad "milk" hue
plus local light catch. If a test frame shows blobs or moving shapes more than the scene, remove/soften
it. Give marsh/alpine/dawn their own tint; preview it in the moonlit scene (fog below night tint is a
cheap win).

### 2.5 Storms, cloud darkening, lightning

- **A Link to the Past lightning** is a colour-math change on fixed frame counts inside a 256-frame
  (~4.27 s) cycle: brighter at frames 3, 36, 88 and back at 5, 44, 90 → flashes of **2, 8, 2 frames**
  with long gaps; thunder at frame 36. So even the classic "double flash" is **three brief brightenings
  per ~4.3 s**, not a 60 Hz strobe ([frameadvance](https://frameadvance.net/techniques/color-math)).
- **Squall** bolts: 6 shapes, 8 frames — **strike, flicker, re-strike, fade**; 64×128 px
  ([source](https://pangamanstudios.itch.io/squall-weather-fx)).
- **Pixel Weather FX**: bolt strikes in 3 shapes with hitboxes, **strike warning on the ground**,
  impact, scorch mark, distant lightning, screen flash, and a thunder signal with distance delay; storm
  cloud bands separate from clear clouds ([source](https://yuzukikaku.itch.io/pixel-weather-fx-vol1)).
- **Terraria**: rain dims sun/moon light and increases cloud cover — overcast is part of the rain
  state, not a separate effect ([Terraria Wiki — Rain](https://terraria.wiki.gg/wiki/Rain)).
- **Chrono Trigger** uses SNES colour math (including averaging) for many weather/transparency effects
  ([White_Pointer Gaming — Chrono Trigger VFX breakdown](https://www.youtube.com/watch?v=JLONKDud51k));
  its 2300 AD future conveys weather through a dark, clouded atmosphere and howling wind rather than
  precipitation ([Chrono Compendium — 2300 A.D.](https://chronocompendium.com/wiki/index.php/2300_A.D.)).
- **Octopath Traveler II** (Trousseau) turns poison-rain into a battle state: purple rain falls at battle
  start, reduces max HP each turn, and the rain "grows stronger" at 50 % HP — visual weather escalation
  tied to gameplay phase ([IGN — Castti Chapter 4](https://www.ign.com/wikis/octopath-traveler-2/Castti_-_Chapter_4),
  [Octopath Traveler Wiki — Trousseau battle](https://octopathtraveler.fandom.com/wiki/Trousseau/Battle)).
- **Modern HD-2D lesson**: Eastward (3D engine, 2D look) and Sea of Stars (fixed isometric 2D pixel art
  with "full-on dynamic lighting" in a custom render pipeline) get atmosphere by putting pixel art
  inside dynamic lighting/fog/tonemapping rather than pasting effects on top
  ([Eastward interview](https://www.gamedeveloper.com/art/eastward-s-creators-share-insights-on-making-pixel-art-adventures),
  [Sea of Stars press kit](https://sabotagestudio.com/presskits/sea-of-stars),
  [Sea of Stars — Wikipedia](https://en.wikipedia.org/wiki/Sea_of_Stars)).

**Takeaway for us.** Storm = cloud coverage up (`SkyState.cloud_coverage` 0.53 → ~0.85–0.9) + cloud
overlay tint shifted to slate `#7E8EAB` + an air multiply veil + the existing dark-cloud hydraulics;
lightning = 8-frame bolt glyph (strike/flicker/restrike/fade) + **mid-tone curve-lift flash** + a
transient **quantized ground light pool** in the atmosphere additive pass; a cluster of 2–3 brightenings
inside ~0.4 s, clusters ≥2.5 s apart (6–18 s random in normal storms), and never more than 3 flashes in
any 2 s window; distant sheet lightning is a faint 2–3 pulse flicker with no bolt. This is how you get
drama without washing the umber ink or tripping flash safety.

### 2.6 Wind and blown stuff (leaves, petals, needles, sand)

- **Pixel Paw's shared wind**: one `wind_at(position)` read by plants, rain, snow, smoke, water and
  sound. Gust bands are ~10 m deep along the wind × 3× across, rolling downwind; wind rises to ~1.5×
  average and falls to ~0.5× between bands; bands move 1.5 m/s (light wind) to 7.5 m/s; heading wanders
  ±30° over minutes; snow in a gale drifts 30–45 m in a 7 s fall and needs turbulence (too much and it
  "floated instead of falling"); drips are pushed less than rain (they bend over 0.4 s); snow drifts
  are drawn out along the wind that laid them ([source](https://pixelpawproductions.com/devlog/pixel-art-wind-simulation/)).
- **YuzuKikaku** wind family: wind lines, gust swirls, tumbling leaves, drifting petals, grass sway
  (weak/medium/strong), sandstorm layer; wind mirrors layers for leftward wind ([source](https://yuzukikaku.itch.io/pixel-weather-fx-vol1)).
- **Fields of Mistria**: "Breezy" states are their own weather with falling cherry blossoms (Spring) or
  leaves (Fall) ([source](https://fieldsofmistria.wiki.gg/wiki/Weather)).
- **Pixor**: falling leaves are flakes in the tree's own colours, 2–3 px, slower than snow, swinging
  side to side as they fall ([source](https://pixor.art/learn/pixel-art-snow)).

**Takeaway for us.** Don't add leaf particles. Use a deterministic **cell-sprite layer** (world-anchored
cells, each with a 3–5 px dyed dither glyph from the biome palette, tumbling on a 4-frame cycle, advected
by the same gust field) and tie wind strength/gust phase to the existing foliage shader. Leaves are a
wind *indicator*: sparse, gust-driven, in the biome's own colors (autumn oranges, blossom pinks, meadow
fluff, taiga needles, rainforest leaf glints, highland grit, savanna straw).

### 2.7 Heat shimmer, dust devils, sandstorm

- **Dimension Almios' heat-haze guide** (Godot, 2D canvas item): read the screen behind a rect and
  shift it with two layers of rising value noise; side shift 2× the vertical; fade the mask at top,
  sides and bottom so no hard rect edge shows; **keep strength 4–8 px ("20 reads as water or a portal")**;
  for pixel art snap the shift to whole art pixels (half-pixel shifts vanish); must be drawn after what
  it bends; stacking screen-reading nodes needs a backbuffer copy. Source:
  [How to make a heat haze shader in Godot 4](https://dimensionalmios.github.io/guides/godot-4-heat-haze-shader).
- **Mario Sunshine-inspired shimmer** in a pixel pipeline: draw the scene, then offset each pixel by a
  rising noise value so straight edges wobble. Related Godot shader: [Yoshi's Island Shimmer / Heat Haze](https://godotshaders.com/shader/yoshis-island-shimmer-heat-haze-distortion).
- **Art-direction fit**: heat haze suits sunlit sand and desert ground, not a whole-screen post effect;
  paired with dust devils (spiral of 2–3 px dither dots, 5–8 px base, 18–30 px tall) and a sandstorm
  veil. Use the project's desert dust palette (`fx.rs`): `[255,238,190]`, `[246,214,146]`,
  `[206,158,98]`, streak `[250,226,170]`.

**Takeaway for us.** Desert weather = 1–2 dust devils visible at once + heat-shimmer patches of 1–2 px
pixel-snapped wobble near hot ground + occasional sand streaks; never a full-screen wavy filter. Fade
shimmer to zero at dusk/night and when cloud cover/rain is high.

### 2.8 Aurora?

Because the camera looks down at the ground, an aurora has no on-screen sky to live in. The equirect
sky texture (`sky_tex`, 512×256) is only sampled by water reflections and the sky pass. Recommendation:
**do not build an aurora ground overlay.** If the art pillar ever wants one, put two soft dithered
curtains in the sky pass's polar region (teal `#3FD6B6`, violet `#7C5CE0`, low intensity) so they show
up in water reflections and the cloud-free night sky for free. Treat this as P3/optional.

---

## 3. Proposed visual language for this game

### 3.1 Signature motifs (named so code and art reviews share a vocabulary)

- **Engraved rain** — 1 px stair-stepped diagonal strokes (a 1-px line per row, no anti-aliasing, no
  motion blur), brighter at the head and fading to a faint tail, layered far/mid/near. Reads as
  pixel-art craft, not a screen-space noise field.
- **Bayer veil** — every soft thing (fog, snow cover, wet onset, weather blend) appears through the
  project's 4×4 world-anchored dither in 4 discrete levels; transitions "dither in", never fade like a
  video filter. Puddles are **sky-holes**: flat irregular patches of the local ground ramp one step
  darker and cooler, with a 1 px sky glint and dashed ripple rings.
- **Sky-holes** — puddles/snow read as openings in the ground: puddles sample the sky color (blue day,
  warm dusk, indigo night, lamp gold near lights); snow is the pale sky landing on up-facing surfaces.
- **Lamp-warm storm** — the world goes cool slate/indigo, but lanterns, glowcaps and fires keep full
  warm pools; lightning is a brief blue-white *exposure lift* and a quantized ground pool, never a white
  rectangle.
- **One wind** — one gust field in the world: rain slant, leaf paths, fog lean and grass sway all change
  together as a gust travels.
- **Regional skies** — weather is chosen by biome and season: snow in alpine/taiga, leaf/petal falls in
  autumn/spring, marsh mist, desert dust, rainforest downpours, coastal sea fog + gale, savanna fluff,
  highland grit. A global "rain everywhere" switch is the fallback, not the design.

**Readability bar (VFX practice).** Weather is ambient VFX, so it must communicate without adding
visual noise: Riot's VFX style guide opens with "we don't love visual noise that ruins our experience
playing" and puts gameplay clarity first; GDC's *Art Directing VFX for Stylized Games* and *Critiquing
Game Visuals* describe the same review discipline (is the character as visible as it should be?). In
practice: if a state makes the explorer, a threat, or an interactable harder to find, it is a bug even
if the frames look pretty. Sources:
[Riot VFX Style Guide](https://web.archive.org/web/20260524210202/https:/nexus.leagueoflegends.com/en-us/2017/10/dev-leagues-vfx-style-guide),
[Art Directing VFX for Stylized Games](https://www.youtube.com/watch?v=x30j-PUN1G4),
[Critiquing Game Visuals](https://www.youtube.com/watch?v=Dm24XyRPMwg).

### 3.2 Weather state model (values are suggested ranges)

| Variable | Range | Fed by / rate | Drives |
|---|---|---|---|
| `cloud_cover` | 0…1 (clear 0.35–0.5; overcast 0.8–0.92) | blend 4–8 s between states | `SkyState.cloud_coverage`, sky/reflection cloud banks, cloud-shadow dither, ambient dimming |
| `precip` (0…1) | drizzle 0.2, rain 0.55, downpour 0.85, storm 1.0 | ramps in 1–2 s after cloud cover | streak count, splash rate, audio |
| `wetness` | 0…1 | +1/40 s at full rain; puddles from 0.6; dries 2–3× slower; frozen below 0 °C | ground wet multiply, puddles, splash rings → rings |
| `standing_water` | 0…1 | +1/60–90 s after `wetness≥0.6`; drains slowly | puddle area, ring coverage |
| `snow_cover` | 0…1 in 4 stages | +1/90–150 s at full snow; melts 1.5–2× slower | snow-cover dither mask, flake rim logic |
| `fog` | 0…1 | 3–6 s blend | 2–3 fog bands, local light halo |
| `wind` | 0…3 (existing `wind_strength` scale) + gust multiplier 0.5–1.5 | weather target + existing gust noise | rain slant, snow drift, leaf cells, fog drift, foliage |
| `temperature` | °C (or 3 states) | daytime/night bias | rain >2 °C, sleet 0–2 °C, snow <0 °C, puddle freeze <0 °C |
| `shimmer` | 0…1 | peaks sunny midday in desert, 0 at night/rain | heat-haze patches, dust devils |
| `lightning_timer` | state machine | 6–18 s random, cluster rules §5.4 | bolt frames, curve-lift flash, ground pool, thunder delay |

**State composition table** (suggested starting weights; each number is a layer weight, not opacity):

| Weather | veil/fog | precip density | wetness | snow | particles (wind) | lightning | notes |
|---|---|---|---|---|---|---|---|
| Clear | 0 | 0 | decays | melts | petals/pollen only in wind | 0 | keep 1× brightness |
| Breezy | 0 | 0 | dry | — | 12–25 leaves/petals in view | 0 | shadows stay crisp |
| Cloudy | 0.35 | 0 | 0 | 0 | occasional leaf | 0 | coverage 0.65–0.75 |
| Drizzle | 0.25 | 0.2 (30–50 streaks) | slow | — | 0–5 | 0 | streaks 4–7 px, slant 6–10° |
| Rain | 0.5 | 0.55 (110–150 streaks) | full | — | few leaves | 0 | far+mid+near layers |
| Storm | 0.9 | 1.0 (180–230 streaks) | full | — | 8–15 leaves torn | clusters 6–18 s | cloud tint + gusty slant |
| Fog | 0.8–1.0 (bands) | 0–0.15 | damp (slow) | — | 0 | 0 | 2–3 slow bands |
| Snow | 0.4 | 0.5 (200–280 flakes) | frozen | grows | snow puffs | 0 | flakes 1–2 px |
| Blizzard | 0.9 | 0.9 (360–460 flakes + haze) | frozen | grows fast | 0–6 | 0 | slant 35–50°, strong sway-out |
| Heat/dust | sand veil 0.35 | 0 (sand streak 0.3) | dry | 0 | 1–2 dust devils | 0 | shimmer patches |
| Leaves (autumn) | 0 | 0 | dry | 0 | 15–30 | 0 | gust-banded |
| Petals (spring) | 0 | 0 | dry | 0 | 10–20 | 0 | lighter, slower rise-fall |

### 3.3 Transitions (how weather changes)

- Follow the nice state ladder used by Fields of Mistria / Pixel Weather FX: clear → cloudy → drizzle →
  rain → storm and the reverse; snow/blizzard and fog are parallel ladders rather than a single slider.
- Sky/cloud and wind targets interpolate over 4–8 s (existing `SkyState` factors drive the tint mix);
  precipitation density eases in 1–2 s after the sky; wetness/snow lag by tens of seconds.
- Render every veil/ground blend through **quantized dither thresholds** (e.g. 6–8 steps) so a
  transition literally dithers from one state into the next; keep the dither threshold world-anchored
  and monotonic (no shimmering edges).
- Do **not** cross-fade two precipitation patterns (ghosting); instead ramp density and layer weights.
- Weather writes the existing `FoliageConfig.wind_strength` (and its gust phase) so the world reacts
  even before rain arrives; release it back toward its normal value when weather clears.

### 3.4 Biome weather identities (suggested table)

| Biome | Character | Palette hooks (existing `fx.rs`) |
|---|---|---|
| Emerald Meadow | Sunshowers, blossom/petal breeze, soft rain | warm-white petals `[250,246,232]`; wet multiply `#8FA9CC` |
| Autumn Woodland | Gusty leaf-fall; wet ochre leaves | chip `[244,150,62]`/`[214,86,56]`, streak `[236,186,120]` |
| Boreal Taiga | Cold grey rain → sleet → snow; pine needles in wind; low cool mist | dust `[214,220,206]/[174,186,172]/[124,138,128]`; needles `[146,196,132]/[222,232,214]` |
| Snowy Alpine | Snow, blizzards, blue-shadowed cover | snow `[255,255,255]/[216,236,252]/[168,206,240]`; ring `[156,198,240]/[110,154,208]` |
| Gloamfen Marsh | Mist banks, green-grey fog, low fog over water, fireflies stay visible | marsh mist `#AEC4B0`; glow `[206,242,120]` |
| Sunlit Savanna | Heat haze starts, dry wind, straw fluff, rare thunderstorm | `[255,226,124]/[190,140,70]`, fluff `[252,232,170]` |
| Sunbaked Desert | Dust devils, sand streak veil, shimmer; no snow | `[255,238,190]/[246,214,146]/[206,158,98]` |
| Rainforest | Frequent warm downpours, big splash rings, leaf glints, steam-like light mist after rain | chip `[170,232,110]/[104,168,88]`, glint `[150,236,228]` |
| Highland Rock | Wind, grit, thin cold fog, lightning storms in summer | dust `[226,224,214]/[188,186,178]/[136,134,130]`, grit `[196,202,210]` |
| Coastal | Sea fog, gales, salt haze; sea already has wave/storm states | fog `#C7D5D4` + `#C9D8E4`, wet `#8FA9CC` |

---

## 4. Suggested palette & atmosphere values

All hex values are **sRGB display values**; shaders should convert with the existing sRGB→linear
helpers (`atmosphere.wesl:33-42`, `night_tint.wesl:13-26`). Linear triples are included so the numbers
can be pasted into WESL constants directly. Blend percentages are *overlay strengths* (multiply mix
factor or alpha), to be tuned at 1×.

For reference, community rain palettes show the same structure these suggestions use — a dark cool
range plus one warm accent: Lospec's [rainy afternoon](https://lospec.com/palette-list/rainy-afternoon)
(`#151a1e #323137 #403847 #43362a #534039 #3f5955 #3e6356 #5d5f6d #737e92 #a0b4b8`) and
[Night Rain](https://lospec.com/palette-list/night-rain)
(`#000000 #012036 #3a7baa #7d8fae #a1b4c1 #f0b9b9 #ffffff #ffd159`). We keep the project's own ramps
and only borrow the blue-shift + warm-accent logic.

### 4.1 Time-of-day handling

Reuse `SkyState` factors (`day_factor`, `twilight_factor`, `night_factor`) and mix the three rows per
channel, normalized: `w = {day, tw, night} / (day+tw+night)`. Fog at z 4.9 is additionally night-tinted
by the existing overlay — choose its day/dusk colors and let night tint do the work, or use the night
row only if fog sits above night tint.

### 4.2 Rain: air, streaks, ground, puddles, splashes

| Token | sRGB | Linear | Where / cap |
|---|---|---|---|
| `wet_day` | `#8FA9CC` | (0.275, 0.397, 0.604) | Wet-ground multiply, day: 0.18–0.25 |
| `wet_dusk` | `#8D8AB8` | (0.266, 0.254, 0.479) | Wet multiply, dusk: 0.20–0.26 |
| `wet_night` | `#56649A` | (0.093, 0.127, 0.323) | Wet multiply at night (if below night tint use ≤0.16; night tint adds more) |
| `veil_day` | `#A8BDD6` | (0.392, 0.509, 0.672) | Rain air multiply, day: 0.08–0.12 |
| `veil_dusk` | `#9792BA` | (0.309, 0.287, 0.491) | Rain air multiply, dusk: 0.10–0.14 |
| `veil_night` | `#4D5C92` | (0.074, 0.107, 0.287) | Optional above-night air multiply 0.06–0.08 (night tint usually suffices) |
| `streak_near_day` | `#E6F1FA` | (0.791, 0.880, 0.956) | Near rain streak alpha 0.55–0.75 (downpour up to 0.8) |
| `streak_far_day` | `#B4C8DA` | (0.456, 0.578, 0.701) | Far layer alpha 0.25–0.40 |
| `streak_near_dusk` | `#FFE1C8` | (1.000, 0.753, 0.578) | Dusk near streak (warm sunset catch), alpha 0.50–0.70 |
| `streak_far_dusk` | `#B2B8D8` | (0.445, 0.479, 0.687) | Dusk far, alpha 0.25–0.35 |
| `streak_near_night` | `#A9BFEC` | (0.397, 0.521, 0.839) | Night near, alpha 0.40–0.55 |
| `streak_far_night` | `#7185B8` | (0.165, 0.235, 0.479) | Night far, alpha 0.20–0.30 |
| `splash_young` | `#CFE4F1` | (0.624, 0.776, 0.880) | Terrain splash / ring young (alpha 0.7–0.9) |
| `splash_old` | `#86A5C2` | (0.238, 0.376, 0.539) | Ring old / break-up |
| `water` | `#B0E8EC` | (0.434, 0.807, 0.839) | Rain-on-water ring body — matches existing water splash |
| `water_hi` | `#F0FDFC` | (0.871, 0.982, 0.973) | Ring highlight — matches existing foam |
| `puddle_sky` | `#9DB8D2` | (0.337, 0.479, 0.644) | Puddle body tint: ground×0.76 then mix toward this 0.14–0.18 |
| `puddle_glint` | `#E3F2FB` | (0.768, 0.888, 0.965) | Day glint, 0.55 |
| `puddle_glint_dusk` | `#F3D6B8` | (0.896, 0.672, 0.479) | Dusk glint, 0.50 |
| `puddle_glint_moon` | `#9CB8F0` | (0.332, 0.479, 0.871) | Moonlit glint, 0.40 |
| `puddle_glint_lamp` | `#FFD28A` | (1.000, 0.644, 0.254) | Glint near lanterns/fires, 0.45 |
| `puddle_rim` | `#B7D3E6` | (0.474, 0.651, 0.791) | 1 px broken rim, 0.30 |

Ground rules: the wet multiply is applied **below z 0.15** (water then covers it) and below shadows so
the existing 18×6 contact shadows still ground characters on wet ground. Puddles are irregular 2–3-step
dither ellipses in the ground's own ramp, one tone darker + `puddle_sky`; no continuous gradients.
Length of wetness stages: dry → spotty (first 10 s) → even damp (25–35 s) → soaked + puddles (after
60 % wetness; fill over 60–90 s).

### 4.3 Snow

| Token | sRGB | Linear | Use |
|---|---|---|---|
| `flake_near` | `#FFFFFF` | (1.0, 1.0, 1.0) | Near flakes alpha 0.85–0.95 (never HDR) |
| `flake_mid` | `#E8F4FF` | (0.807, 0.905, 1.0) | Mid alpha 0.6–0.7 |
| `flake_far` | `#C9DDF5` | (0.584, 0.723, 0.913) | Far alpha 0.35–0.50 |
| `flake_rim` | `#BFD8F4` | (0.521, 0.687, 0.905) | 1 px edge/shadow when a flake crosses snow ground |
| `snow_add_day` / `snow_mul_day` | `#DCE8F8` / `#C4D8F0` | (0.716, 0.807, 0.939) / (0.552, 0.687, 0.871) | Air veil, day: add 0.04 + multiply 0.08–0.10 |
| `snow_add_dusk` / `snow_mul_dusk` | `#E8D4D8` / `#A8B6DA` | (0.807, 0.658, 0.687) / (0.392, 0.468, 0.701) | Air veil, dusk: add 0.04 + multiply 0.08–0.10 |
| `snow_add_night` / `snow_mul_night` | `#B9C9F2` / `#6273AB` | (0.485, 0.584, 0.888) / (0.122, 0.171, 0.407) | Air veil, night: add 0.05 + multiply 0.10 |
| `snow_lit` | `#EFF5FA` | (0.863, 0.913, 0.956) | Snow cover highlight (use sparingly, not a full white field) |
| `snow_body` | `#D6E3F0` | (0.672, 0.768, 0.871) | Snow cover body |
| `snow_shade` | `#A9C0DE` | (0.397, 0.527, 0.730) | Snow shadow (blue/lilac, never grey) |
| `snow_deep` | `#7E99C0` | (0.209, 0.319, 0.527) | Deep snow troughs / buried detail |

Accumulation = 4 discrete stages of a world-anchored dither mask (0, ~33 %, ~66 %, ~85 % coverage) on
**up-facing ground only** (relief kind 0, elevated 0); retain the existing `Snowy` biome ramp when the
biome is already snowy; do not cover outlines or UI. Snow caps on props are 1–2 px thick white shapes on
up-facing silhouette rows, generated once per sprite state, not per frame. Cover tone steps should sit
between the biome's snow floor and `snow_body`/`snow_shade`.

### 4.4 Fog / mist

| Token | sRGB | Linear | Use |
|---|---|---|---|
| `fog_day` | `#C7D5D4` | (0.571, 0.665, 0.658) | Temperate/coastal day fog; 0.10–0.18 per band, cumulative ≤0.30 |
| `fog_morning` | `#D8CBC6` | (0.687, 0.597, 0.565) | Dawn/morning mist; 0.12–0.20 |
| `fog_dusk` | `#B6A6BE` | (0.468, 0.381, 0.515) | Dusk fog; 0.12–0.20 |
| `fog_night` | `#5E6FA4` | (0.112, 0.159, 0.371) | Night fog if placed above night tint; 0.10–0.16 (below night tint, day/dusk colors are auto-tinted — don't double-tint) |
| `fog_marsh` | `#AEC4B0` | (0.423, 0.552, 0.434) | Gloamfen green-grey mist |
| `fog_alpine` | `#C9D8E4` | (0.584, 0.687, 0.776) | Cold mountain mist |

Dither every band through 4 levels (`alpha_steps = {0, 0.25, 0.5, 0.75} × band_alpha × weight`); a band
is a soft ridge of noise, 24–64 px thick, 120–220 px wavelength, drifting 3–12 px/s. Fade every band to
zero before the view edges (no rectangular band edge), keep it off the HUD, and cap cumulative fog alpha
at ~0.30 so outlines survive.

### 4.5 Storm / overcast / lightning

| Token | sRGB | Linear | Use |
|---|---|---|---|
| `cloud_clear` | `#9EC2F0` | (0.342, 0.539, 0.871) | Existing clear cloud tint (reference) |
| `cloud_storm` | `#7E8EAB` | (0.209, 0.270, 0.407) | Storm cloud overlay tint; coverage 0.80–0.90 |
| `storm_veil_day` | `#7F8FAF` | (0.212, 0.275, 0.429) | Whole-view air multiply, day: 0.08–0.12 |
| `storm_veil_dusk` | `#6A6796` | (0.144, 0.136, 0.305) | Dusk: 0.10–0.14 |
| `bolt_core` | `#FFFFFF` | (1.0, 1.0, 1.0) | Bolt center (≤1.0; optional 1.05–1.15 tiny core if bloom is wanted) |
| `bolt_inner` | `#D7DEFF` | (0.680, 0.730, 1.0) | Bolt body/secondary branches |
| `bolt_halo` | `#93A5F2` | (0.292, 0.376, 0.888) | 1 px halo / glow, alpha 0.25–0.35 |
| `flash_tint` | `#BFCBFF` | (0.521, 0.597, 1.0) | Curve-lift tint: `c += g·c·(1−c)·flash_tint`, g 0.35–0.7 (suggested day ~0.6–0.7, night ~0.35–0.5) |
| `pool_lightning` | `#AEBDFF` | (0.423, 0.509, 1.0) | Local quantized ground pool, 6 bands, radius 44–64 px; 0.10–0.16 day, 0.18–0.26 night |
| `sheet_far` | `#A8B2EC` | (0.392, 0.445, 0.839) | Distant sheet lightning: additive 0.03–0.06, 2–3 pulses, no bolt |

Storm balance: target ~65–75 % of clear-day midtone brightness under full overcast, never below ~60 %;
cloud cover change is what sells the storm, the veil is only a seasoning. A storm should still show the
blue-biased multiply signature (reds cut more than blues) and keep warm local pools.

### 4.6 Wind-blown leaves, petals, needles, straw, grit (biome identity)

Use the **existing `theme_palette` values** (already vetted against the painted ground); the only
suggested new pair is the optional blossom pink (marked below) for spring petals:

| Biome | Primary | Secondary | Glint/streak | Size at 480×270 |
|---|---|---|---|---|
| Autumn Woodland | `#F4963E` | `#D65638` (plus `#8C622A` dark) | `#ECBA78` | 3–5 px leaf, 4-frame tumble |
| Emerald Meadow (petals) | `#FAF6E8` warm white | `#F4C4D0` blossom pink (new, optional) | shade `#D894A8` (new, optional) | 2–3 px petal, slow spin |
| Boreal Taiga (needles) | `#92C484` | `#DEE8D6` | — | 2–4 px needle, narrow |
| Sunlit Savanna | `#FFE27C` | `#BE8C46` straw | fluff `#FCE8AA` | 2–3 px straw/fluff |
| Rainforest | `#AAE86E` | `#68A858` | glint `#96ECE4` | 3–4 px leaf, rare |
| Highland Rock | grit `#C4CAD2` | dust light `#E2E0D6` | — | 1–2 px grit flecks |
| Snowy Alpine (snow clumps) | `#FFFFFF` | `#D8ECFC` | `#A8CEF0` | 2–3 px clump puff |

Drift: leaves fall 25–45 px/s with 60–110 px/s horizontal wind at gust peaks, tumbling 4 frames at
8–10 fps; petals rise/fall ±10 px/s with 15–40 px/s horizontal drift. Emission is by view-width density
(12–25 in view during gusty weather), not per-player. Cap the count and let wind swallow them off-screen
(no collision needed).

### 4.7 Desert heat / dust

| Token | sRGB | Linear | Use |
|---|---|---|---|
| `dust_light` | `#FFEEBE` | (1.0, 0.855, 0.515) | Dust-devil lit dots, 1–2 px |
| `dust_mid` | `#F6D692` | (0.922, 0.672, 0.287) | Dust-devil body |
| `dust_deep` | `#CE9E62` | (0.617, 0.342, 0.122) | Dust-devil shade / low wisp |
| `sand_streak` | `#FAE2AA` | (0.956, 0.761, 0.402) | Ground-hugging streaks (2–5 px, 0.25–0.4) |
| `shimmer_tint` | `#FFE3A8` | (1.0, 0.753, 0.367) | Optional ≤0.03 additive warmth over refracting patches; or leave off and refract only |

Sandstorm veil: multiply `#D9B37C` at 0.08–0.14 with the same 4-level dither; reduce cloud/sky contrast
rather than whitening the frame. Heat shimmer = local 1–2 px pixel-snapped refraction over sunlit sand
patches, strongest at midday; no full-screen wobble (see §6.8).

### 4.8 Optional aurora

No ground overlay. If added later: sky-pass-only teal `#3FD6B6` and violet `#7C5CE0`, low intensity,
poles of the equirect sky; visible at night in the sky texture and mirrored in water reflections.

---

## 5. Motion & timing at 480×270 (suggested numbers)

All speeds are **virtual px per second on the 480×270 view** (not world-projected), because precipitation
is the near-camera voice. Anchor *phase* in world space (see §6.2) so it doesn't stick to the camera.
For comparison: Stardew's rain works out to ~130–170 px/s at 270p (0.5–0.65 view-heights/s) with
18–27° slant; ALttP's is ~250–300 px/s at 270p equivalent (~1.1 view-heights/s, ~3°). Ours should sit
between them: readable streaks, clearly moving.

### 5.1 Precipitation

| Layer | Fall speed | Streak length | Width | Alpha | Slant from vertical | Density (cells / 480×270) |
|---|---|---|---|---|---|---|
| Rain — far | 170–220 | 3–5 px | 1 px (sparse pixels) | 0.25–0.35 | 8–14° | 1 per ~24×24 cell, 30 % on (~65 drops) |
| Rain — mid | 280–350 | 7–10 px | 1 px | 0.45–0.60 | 14–20° | 1 per ~32×44 cell, 50 % on (~45 drops) |
| Rain — near | 380–470 | 10–14 px | 1 px | 0.60–0.75 | 18–26° (gusts to 32°) | 1 per ~56×80 cell, 55 % on (~16 drops) |
| Drizzle | 190–240 (all layers ×0.8) | 4–7 px | 1 px | 0.35–0.5 | 6–10° | count ×0.35, no near layer |
| Downpour / storm | near up to 520; far/mid ×1.15 | near 10–16 px | 1 px | near 0.7–0.8 | 20–30°, gusts 38° | count ×1.5–1.8 |
| Snow — far | 28–42 | 1×1 (occasional 2 px vertical) | 1 px | 0.35–0.50 | wind drift ±, sway | 1 per ~18×18 cell, 35 % on (~140 flakes) |
| Snow — mid | 50–70 | 1–2 px | 1 px | 0.6–0.7 | sway 4–7 px, λ 32–64 px | 1 per ~26×26 cell, 35 % on (~67 flakes) |
| Snow — near | 75–95 | 2×2 / plus, rare 3 px | 2 px | 0.85–0.95 | sway + wind | 1 per ~44×48 cell, 25 % on (~15 flakes) |
| Blizzard | 100–160 | 2–3 px streak + haze | 1–2 px | 0.7–0.9 | 35–50° all layers | total flakes ×1.8, haze veil |

- Drop motion is **smooth each frame but snapped to whole virtual pixels**; the streak is the line from
  the head back along its velocity, drawn one pixel per row (never 2 px wide, never a gap).
- Stair-step cadence: for a 1-in-3 slope, the line moves 1 px sideways every 3 rows — integer Bresenham,
  no anti-aliasing.
- Layer separation: far layer is dimmer, slower, shorter, slightly more horizontal drift; near layer
  has the largest streak and alpha. Three layers are enough; `Squall` documents 2–4.
- Density changes **per state and per gust**: multiply the hash "on" threshold by `precip` and
  `gust_multiplier` (0.5–1.5). Do not fade single-drop alpha with intensity.
- Splashes:
  - Terrain: 2–3 frames (touch → 2–3 px scatter → fade), ~5px footprint; 10–18 % of land area active
    during rain, 20–30 % in a downpour; camera-independent ticks.
  - Water/puddles: 1 px dashed ring expanding 3 → 5 → 7 → 9 px (4 stages), each stage held ~90–120 ms
    (stepped at ~8–10 fps, never per 60 Hz refresh); use `water`/`water_hi`; no splash on ice
    (−1 °C drizzle) — sleet may use a 1-frame white tick.
  - Snow ground: no ring; occasional 1-frame 2-px puff where a near flake lands (sparse).
- Snow sway: deterministic S-curve per flake (`x = sway_px * sin(phase + fall * k)` + tiny secondary
  wobble); near flakes drift ±4–7 px, far ±2–3 px; a few flakes may rise slightly in gusts.
- Cadence quantization: flake sway phases, leaf tumble frames and ring stages step at 8–12 fps; drop
  and flake fall positions update every frame (snapped). This matches the project's existing 6 fps
  caustics and 5–6 fps ambient loops without making rain look choppy.

### 5.2 Wind, gusts, leaves, fog

| Thing | Value |
|---|---|
| Gust field | Reuse foliage gust math: bands λ ≈ 380 world px, drift 110 world px/s, scale 1/380, 2 noise octaves; visible gust front crosses a 480 px view in ~3.5 s |
| Weather-scale gust | additional slow pulse 8–16 s, 0.5×–1.5× on density/slant/leaf count; heading wanders ±20–30° over minutes (Pixel Paw) |
| Rain slant | base ~14–20° from vertical in the foliage wind azimuth; gust adds up to +12°; downpour/storm adds +4–8° |
| Leaf cells | 12–25 in view during breezy; 8–15 torn leaves in storm; fall 25–45 px/s, horizontal 60–110 px/s at gust peaks, 4-frame tumble at 8–10 fps |
| Petals | 10–20 in view; fall/rise ±10 px/s, horizontal 15–40 px/s |
| Fog bands | 2–3; drift 3–6 px/s (far) / 8–14 px/s (near); λ 120–220 px; band thickness 24–64 px; alpha ≤0.18–0.22 each; cumulative ≤0.30 |
| Fog parallax | world-locked at 1.0 (ground mist); optionally 0.75–0.9 for high mist; never camera-locked (ALttP pauses drift in some areas; de-tune if it reads busy) |

### 5.3 Wetness, puddles, snow cover

| Process | Suggested timing | Notes |
|---|---|---|
| Wetness 0 → 1 (full rain) | 35–40 s | spotty dark patches first (~10 s), even damp by ~25–30 s |
| Puddles start | wetness ≥ 0.6 | grow (standing water 0 → 1) over 60–90 s of rain |
| Drying after rain | 90–150 s typical (2–3× wetting); warmer/faster in sun, slower cold | below 0 °C, freeze instead of dry |
| Puddle freeze | after `temperature < 0` and wetness high | pale ice tint, no rings; still reflects sky |
| Snow cover 0 → 1 | 4 stages, 90–150 s in steady snow, faster in a blizzard | 0 / ~33 / ~66 / ~85 % coverage; never full white; melt 1.5–2× slower |
| Freeze/thaw | snow at ≤0 °C; sleet 0–2 °C; rain >2 °C (Pixel Paw thresholds) | temperature state comes from biome + time, not from the renderer |
| Reset/teleport | snap wetness/snow to the destination biome's baseline | avoid importing rain into a desert |

### 5.4 Lightning timing & flash safety

- **Bolt glyph**: generated per strike (recursive midpoint displacement, 2–3 px step, 1 px thick core,
  occasional 1 px branches); 8 frames at ~12–15 fps: `strike(1–2) → flicker gap(1–2) → re-strike(2–3)
  → fade(2–3)`; hold the last frame ≤2 ticks. Distant lightning = no bolt, just 2–3 faint sheet pulses
  (0.04–0.06 additive, 20–40 ms each, 80–160 ms apart).
- **Double-flash envelope** (60 fps tick schedule, suggested): on 2 frames → off 3 frames → on 3–5 frames
  at 70 % gain → off 4 frames → fade 3 frames. Total ≤0.4 s; one cluster per strike. This mirrors
  ALttP's 2 / 8 / 2-frame pattern over ~4.3 s and Squall's 8-frame bolt.
- **Cluster spacing**: random 6–18 s between strikes (storm), **minimum 2.5 s between clusters**, never
  more than 3 flashes in any 2 s, and no more than ~3 full-screen luminance jumps per second (in
  practice ~0.7/s). The quiet gaps are part of the drama; don't fill them with flicker.
- **Full-screen flash**: use the **curve-lift** formula `c += g·c·(1−c)·flash_tint` with g 0.35–0.7,
  2–5 frames, never additive white. Measured: g=0.6 on `#428030` grass gives ~(75,144,61) vs (66,128,48);
  at the same time the outline stays ~(46,34,19) vs (40,28,13). Additive 0.08 would give (71,69,82) —
  visibly grey-blue ink. If the team wants a simpler exposed additive flash, cap the full-screen portion
  to ≤0.04–0.06 of `#BFCBFF` and keep it ≤2 frames; the curve-lift is preferred.
- **Local ground pool**: inject a transient light into the existing additive atmosphere pass:
  position at the bolt's ground contact, radius 44–64 px, 6-band `quantize_dither` (same `bayer4(wpx)`),
  color `#AEBDFF`, strength 0.10–0.16 by day / 0.18–0.26 by night, lifetime 4–6 frames flash + 6-frame
  decay; optionally a tiny HDR core at the contact point (≤1.2, 3–4 px, brief) since only tiny cores
  bloom in this project.
- **Photosensitivity**: per Xbox Accessibility Guideline 118, a luminance flash is a ≥10 % luminance
  change, the darker value being below 0.8; its failure list includes **more than ~3 flashes/s** and
  **flashes covering ~20 % or more of the screen**, and red flashes are stricter; mitigations are lower
  contrast, lower frequency, smaller flash area. MDN notes the consensus is ≤3 flashes/s with 5–30 Hz
  most provocative, and some
  people are sensitive below 3 Hz. So: keep the big area (screen) below ~10 % luminance change and rare,
  keep the exciting part **small and local** (bolt + pool), never saturated red, and offer a
  **Reduce lightning flashes** option (screen flash off; pool/bolt only; optionally cluster spacing ×2).
  Sources: [XAG 118](https://docs.xbox.com/build/game-principles/accessibility/xag-deep-dives/xag-118-photosensitivity),
  [MDN seizure disorders](https://developer.mozilla.org/en-US/docs/Web/Accessibility/Guides/Seizure_disorders),
  [W3C Understanding 2.3.1](https://www.w3.org/WAI/WCAG22/Understanding/three-flashes-or-below-threshold.html).

### 5.5 Heat shimmer / dust devils

- Shimmer: two octaves of rising noise (side-shift 2× the vertical, per Dimension Almios), **1–2 px
  pixel-snapped shift**, wavelength ~24–48 px, drift ~1.4 "waves/s" upward; mask fades at patch edges and
  at the bottom; only on sunlit desert sand at midday; ramps to 0 at dusk/night or when raining/
  overcast; no shimmer over water/cliff faces. Strength must stay under ~3 px or it reads as water.
- Dust devils: 1–2 alive, 3–5 s lifetime, base 5–8 px, height 18–30 px, 2–3 px spiral dots every 3–4 px
  of height, drift 18–30 px/s with the wind, dither-dissolve at the end; palette §4.7. Sand streaks:
  2–5 px dashes ground-hugging, 60–140 px/s, 2–4 on screen during gusts.

### 5.6 Transitions & cadence summary

- Sky/cloud/wind target blend: 4–8 s; precip density: 1–2 s ramp after sky; ground wetting/snow lag:
  tens of seconds; fog bands: 3–6 s in.
- All transition rendering quantized to 6–8 dither steps; never cross-fade two precipitation sets.
- Animation hold rates: ring/splash 8–10 fps, leaf tumble 8–10 fps, flake sway phase 10–12 fps, bolt
  12–15 fps, cloud shadow/sky already ≤20 Hz, water caustics 6 fps. Drop/flake translation: every frame,
  snapped to whole pixels.

---

## 6. Shader / implementation recipe (WESL-friendly)

These are reference formulas, not compilable claims; the repo's WESL conventions (`in.world_position`,
`bayer4`, sRGB helpers) apply. The simplest architecture is **two camera-sized overlay quads** (fog at
z 4.9, precipitation/lightning at z 5.2) plus a **ground weather pass** at z ~0.05 and transient
world-decal splashes; no per-drop entities, no new render passes.

### 6.1 Uniforms (per weather overlay)

Suggested packed layout (reuse the project's Vec4 packing style):

```
struct WeatherUniforms {
  // (elapsed_secs, view_w, view_h, time_step)        —— time_step = 1/12 s animation grid
  time_and_screen: vec4<f32>,
  // (day, twilight, night, precipitation 0..1)
  mood_and_precip: vec4<f32>,
  // (wetness 0..1, snow_cover 0..1, fog 0..1, storm 0..1)
  ground_and_air: vec4<f32>,
  // (wind_x_world, wind_y_world, wind_gust 0.5..1.5, zoom)
  wind: vec4<f32>,
  // (player_view_x, player_view_y, fade_radius_px, flash_curve_gain)
  player_and_flash: vec4<f32>,
  // (bolt_seed, bolt_x, bolt_y, bolt_age_0..1)   bolt_age<0 → none
  lightning: vec4<f32>,
  // (shimmer 0..1, temperature_c, biome_flags, reduce_flashes 0/1)
  extras: vec4<f32>,
};
```

Bind only what each quad needs; the fog quad can skip the ground fields. Keep the **existing**
`SkyState` factors and `FoliageConfig.wind_strength` as the source of truth and write the uniforms only
when values change (Pixel Paw: "write only on change").

### 6.2 World-anchored precipitation cells (rain, snow, sand)

Anchor by world position; convert to cells scaled by zoom so density/length stay stable at 0.5×–2×:

```wgsl
// world px → view-scaled px: keep visual size constant across zoom
let p = in.world_position * u.wind.w;                 // zoom-scaled world view coords
let cell = vec2<f32>(44.0, 64.0);                     // near-layer rain cell (view-scaled px)
let base = floor(p / cell);
let f = fract(p / cell);
let h = hash22(base + layer_seed);                    // deterministic per world cell
// advect the drop with time & wind: phase in [0,1), fall speed = cell.y / cell_lifetime
let fall = fract(h.y + u.time_and_screen.x * speed / cell.y);
let x = fract(h.x + fall * slant * 0.62 + wind_gust_x * ...);   // lane
let on = step(1.0 - density, h.z);                    // density = precip * per-layer base
// pixel-snap to the virtual grid BEFORE shading: floor(p) or floor(p/zoom)
```

- Draw the streak as a line along the drop's velocity for `len` pixels ending at the head. For a
  17–26° slant a simple "one pixel per row, x = head.x − row·tan" is enough; if the slant exceeds 45°
  switch to one pixel per column (Pixel Paw's rule) so it never thickens.
- Head brighter than tail: a 2-step value ramp along the streak (e.g. alpha `a` at head → `0.45a` at
  tail, quantized into 2 bands so it stays pixel-art).
- Do **not** let the cell lattice show: use different seeds, offsets, cell sizes and coverage per
  layer, and include a 1-cell margin around the view. World-cell anchors automatically wrap as the
  camera moves; no per-frame state.
- Zoom rule: cell sizes and speeds are in *view-scaled* px (multiply world_position by zoom), because
  precipitation is near-camera. Ground-anchored things (leaves, splashes, puddles) stay in world px.
- Player readability: attenuate near-layer alpha within `fade_radius` of the player view position
  (e.g. smoothstep over 18–26 px, multiply near alpha by ~0.55); do this only for the near layer and
  never in fog. This keeps the hero readable without a "hole".

### 6.3 Snow

Snow uses the same cell scheme, with a size choice from hash (70 % 1×1, 22 % 2×2/plus, 8 % 3-px cross)
and a deterministic **S-curve sway** per flake:

```wgsl
let swing = sin(phase + (fall_distance / 32.0) * TAU) * sway_px;   // ±3–7 px near, ±2–3 far
let x = head.x + swing + wind_gust * sway_px * 0.8;
```

Flakes are drawn as 1–2 px glyphs; pick color by layer (`flake_far/mid/near`). When a flake's screen
cell overlaps the snow-cover mask, swap its outer pixel to `flake_rim` so it stays visible over pale
ground (Pixor's "flakes over snow" rule). Step sway phases on the 1/12 s time grid to stop shimmer.

### 6.4 Dithered air veils and fog

- Veils are **multiply overlays** via a `specialize()` pipeline like `CloudShadowMaterial` (shader
  returns the factor; no alpha blending) — see `shader_fx.rs:355-390`.
- Fog is an alpha-blended quad at z 4.9 whose alpha is **quantized by the existing Bayer** so the
  screen always shows flat pixel steps:

```wgsl
let wpx = vec2<i32>(i32(floor(in.world_position.x)), i32(floor(-in.world_position.y)));
let raw = fog_band(world_pos, time);                  // 0..1 smooth field
let q = quantize_dither(raw * fog_weight, 4.0, wpx);  // 4 levels, same matrix phase as atmosphere
let col = mix(day_fog, dusk_fog, tw);                 // normalized day/tw weights
return vec4(col, q * 0.20);                           // per-band peak (cap 0.22); composite ≤0.30
```

Band design: 2–3 procedural ridges (stretched value noise, λ 120–220 px), each with its own offset and
drift; at most one band may reach alpha 0.22; keep a 1-cell world margin. If a test frame shows a
"blob", lower band contrast and raise dither step count.

- Snow cover / wetness masks should use the *same* `wpx` Bayer with a stage threshold so transitions and
  clouds share one halftone grain across the whole image.

### 6.5 Ground weather pass (wet, puddles, snow cover)

Two implementation options, in order of 2.5D correctness:

1. **Preferred for decals** (puddles, splashes, ripples): a world-space decal/quad layer at the
   sampler's terrain height with `screen_y = world_y − height_at(world)`. Spawn/draw cells in the
   game's existing y-sort/decals path or a shader cell layer that samples the relief view texture's
   **R (height)** at the screen cell to offset its row; this lands puddles on the terrace the player
   sees rather than on the camera plane. Use **B (kind)** to reject cliff faces (kind 2) for puddles
   and **A (elevated)** for up-facing checks.
2. **Full-view multiply tint** (wetness, snow veil) at z 0.05 — below water at 0.15 and below shadow
   composite at 1.0. This is safe because it is a uniform, low-contrast tint that doesn't need exact
   registration. For snow cover, mask by up-facing relief (`kind == 0 && elevated == 0`) and the
   world-anchored 4-level dither; never cover outlines or the whole frame.
3. If a shader needs terrain height and the relief view texture is unavailable under some setting,
   degrade gracefully to the tint + the game's scatter/decal path for discrete puddles.

Puddles: irregular mask (`fbm` at λ 24–64 px, thresholded by `standing_water` and dithered at the rim);
body = ground color × 0.76 + `puddle_sky` 0.14–0.18; a 1 px broken `puddle_rim`; glint = a short 1 px
horizontal dash (2–4 px) at the puddle's top edge, color by time of day, flicker held 4–6 frames; rings
are separate 3/5/7/9 px dashed cells. Never sample reflections of rain streaks into puddles (Pixel Paw:
rain mirrored in puddles flickered).

### 6.6 Lightning

- **Bolt generation**: recursive midpoint displacement in view/world coordinates (seedable; 2–3 px
  segment step), keep 1 px core; optional one 1 px branch; store/jit per strike. 8-frame envelope at
  12–15 fps (strike/flicker/restrike/fade). Draw bolt and halo in the precipitation quad (above night
  tint) so it isn't darkened; respect the flash-safety cap.
- **Global exposure lift** (`out = c + g * c * (1 - c) * flash_tint`, linear space) needs the pixels
  beneath, which an ordinary overlay quad cannot see. Two routes:
  (a) **Recommended**: a full-view screen-reading quad drawn above the precipitation layer (z ~5.3,
  below the atmosphere/local-light passes and far below the HUD) that is enabled only for the 2–5
  flash frames per cluster. It reads the final world color, applies the lift, and returns opaque color;
  the cost is bounded to those frames.
  (b) **Fallback** if the material path has no screen read: a full-view additive `#BFCBFF` tint capped
  at ≤0.05 for ≤2 frames, accepting a slight outline lift. Prefer (a) — the measured outline
  preservation is the whole point.
- **Local light pool**: extend `AtmosphereUniforms` with a `lightning (x, y, strength, unused)` field and
  add to the additive pass: radius 44–64 px, 6-band `quantize_dither` on `wpx`, `#AEBDFF`, weight by
  `flash_curve`. This reuses the project's light language and clamps whatever is under the lightning
  without inventing a new style.
- **Thunder**: not visual, but schedule it with the distance-delayed thunder signal (Pixel Weather FX's
  thunder delay; ALttP plays thunder on the second flash). Keep flashes and thunder in the same state
  machine so tests can assert cadence.

### 6.7 Wind-blown leaves/petals as dyed dither cell sprites

- World-anchored cells (e.g. 48×36 px view-scaled for leaves → ~75 cells in view, ~25–35 % on when
  breezy → 19–26 leaves), hash gate by wind gust; each has phase, sprite id, flip, frame index on a
  1/10 s grid; position advected by the shared gust field (`p += wind_at(p) * t`). Draw 3×5 px glyphs
  (2–3 colors from `theme_palette`), tumbling by cycling 4 glyphs/flips. No entity pool; count
  stability is guaranteed by cells.
- Selection: biome from the terrain sample or a weather uniform; never spawn autumn leaves over snow
  unless the biome allows; a storm can tear a few green leaves too.
- No collisions, no TTL beyond the cell's off-view wrap; leaves just leave the view. This avoids the
  "spawning around player" antipattern and the particle budget.

### 6.8 Heat shimmer (desert)

- Prefer a mask-limited screen-reading quad over sunlit sand (Godot guide's recipe translated): two
  rising value-noise octaves, horizontal shift 2× vertical, **round shift to whole virtual pixels**,
  strength 1–2 px, fade mask at patch edges (and near the bottom), tint optional (≤0.03). Draw it above
  the ground (z ~0.4) so it bends terrain/props but not the HUD; or above the world at low alpha if the
  whole hot-air column should wobble (not recommended for a top-down view).
- Keep the shimmer state masked to `shimmer > 0`, and suppress it when rain cloud/fog or night is high.
  Heat haze must never be the cause of a full-screen wavy frame (Dimension Almios warns >8 px reads as
  water; ours is 1–2 px, localized).

### 6.9 Accessibility & options

- **Reduce flashes**: screen exposure lift off; keep bolt + ground pool; flash cluster minimum spacing
  doubled. **Reduce weather intensity**: cap precipitation density at ~0.5 and veil/fog alphas at 0.7×;
  **Weather off**: all weather overlays/state weights 0 (wetness/snow clear). Persist settings beside
  existing toggles; document in the HUD/controls line.
- Flash safety self-check: count screen-luminance jumps > ~8–10 %; ensure they never exceed ~3 per second
  and clusters are spaced; no red flash (flash tint blue-violet `#BFCBFF`).

### 6.10 Performance budget

- 480×270 = 129,600 virtual pixels; two camera-sized overlay quads + one ground tint are negligible
  relative to the water/terrain stack. The expensive mistakes are (a) per-drop particles/entities,
  (b) per-pixel loops over many cells, (c) texture fetches per candidate, (d) screen-reading on the
  whole view every frame. Keep each precipitation layer to ≤2 cell lookups/pixel and use hash-only
  (no texture) glyphs where possible; snow/leaves can be single hash cells.
- Reuse the existing cloud-shadow texture and dither instead of adding another full-screen cloud pass.
  Drive sky parameters only on change (sky pass redraws at 20 Hz anyway).
- Zoom 0.5× (960×540 world region) must not quadruple on-screen streaks: cell sizes scale with `zoom`
  in view-scaled coords (see §6.2), or densities are defined per *view*, not per world px.
- Avoid doubling rain in reflections: if water reflections ever sample the world including weather,
  exclude the precipitation layer (rain in reflections can flicker and looks wrong, per Pixel Paw).

---

## 7. Integration pitfalls in a top-down 2.5D low-res canvas

| # | Pitfall | Why it happens here | Mitigation |
|---|---|---|---|
| 1 | Weather covers HUD / night handling wrong | Weather quads are world, HUD is UI; night tint is at z 5.0 | Fog below night (4.9), precipitation above (5.2); never above fireflies (6.5); HUD untouched |
| 2 | Rain visible at full-strength above night tint but looks like HDR white dots | Night scene is dark indigo; white streaks + bloom threshold 1.02 | Self-grade streak colors by mood (night near `#A9BFEC`), keep ≤1.0 linear, alpha ≤0.55; only tiny cores >1 |
| 3 | Outlines washed to blue-grey | Additive/screen lightning or additive rain veil lifts near-black pixels | Curve-lift flash formula; multiply veils; alpha fog through dither; never additive full-screen white |
| 4 | Ground weather floats over cliffs or appears on water | A screen-plane quad ignores `screen_y = world_y − z`; water is at z 0.15 | Wet tint below water; puddles/splash decals height-projected (relief R) or game decals; reject kind 2 cliffs; mask by elevation |
| 5 | Weather glued to camera / "follows the player" | Screen-space UV hashing or particles spawned around the camera/player | World-position cells with wrap + zoom-scaled density; k≈1 parallax; honor "no ambient motes follow the explorer" |
| 6 | Rain inside buildings / on roofs | Rain/splash doesn't know covered areas; top-down roofs are sprites | Use prop/roof footprints or a small cover/occlusion mask to suppress splashes/wet tint; at minimum no splashes on solid footprints; puddles only on open ground |
| 7 | Splashes look like sparkles/stars on water or vegetation | Same glyph for land, water, snow | Three grammars: terrain splat (2–3 frames), water dashed ring (3/5/7/9 px, stepped 8–10 fps), snow puff; none on solids/ice |
| 8 | Visual noise in busy rain/snow (rainforest, blizzard over snow) | Too many small high-contrast pixels; white-on-white flakes | Density caps, 3 layers max, far layer dim, rim on snow-over-snow flakes, lower alpha over bright ground, one precipitation family at a time; fog/snow cover through dither not alpha |
| 9 | Dither crawl/shimmer while scrolling or at 0.5×/2× zoom | Dither anchored in UV/screen or misaligned with existing wpx | Use `floor(world_position.x), floor(-world_position.y)` exactly; test at 2×/3× window; no sub-pixel AA |
| 10 | Stale cloud system / double cloud pass | Adding a second shadow layer or changing coverage per frame | Drive `SkyState.cloud_coverage`/wind and the existing cloud overlay (extend its tint uniform for storm); smooth targets over seconds; only write on change |
| 11 | Light pooling conflicts | Local light pools are placeholders/fixed positions; lightning needs a pool | Add a transient lightning pool to `AtmosphereUniforms` additive pass, 6-band quantize; don't attach any light to the player |
| 12 | Wet/snow state resets or jumps | Weather is global, biomes vary; teleports/seed changes | State machine snap on biome/seed switch; temperature/biome gating; snow never in desert; test transitions |
| 13 | Zoom changes streak density/size | Cell hashing in world px with fixed cell sizes | View-scaled cells for precipitation; world px for ground features; verify at 0.5×/1×/2× |
| 14 | Reflections double rain or flicker | Water/reflection shaders may see weather overlay; puddle mirror sampling | Exclude precipitation from reflections (Pixel Paw); puddles only use flat tint/glints, not scene mirroring |
| 15 | Performance regressions | Per-drop entities, per-pixel multi-cell loops, screen-reading quad every frame | Shader cell model, ≤2 lookups/layer, stagger animation phases, screen-read only during shimmer/flash |
| 16 | Cozy palette destroyed (mud / neon) | Grey multiply, desaturation, or oversaturated blue | Blue multiply tables §4; no desat; keep warm light pools; audit mean saturation/hue per weather vs clear |
| 17 | "Weather only in the air" | No ground response | Wetness/snow/puddle state lag and splash/ring coupling are mandatory parts of rain/snow, not polish |
| 18 | Fog removed or too strong | Fog reads as blobs (Pixel Paw) | Dithered, 2–3 low-alpha bands, world-locked; test at night; be willing to cut it in open scenes |

---

## 8. Visual QA plan

**Method** (consistent with the project rule: previews are deterministic static PNGs; the user does the
GUI playtest): build a deterministic `weather_preview`-style board renderer (fixed seed and fixed
timestamps per state) plus frame strips; inspect at 1× (480×270) and 3×; run automated numeric checks on
the captured frames; then give the lead/user a short playtest checklist.

### 8.1 Capture matrix

- **Times:** Noon (day=1), Sunset (twilight peak), Midnight (night=1), plus Morning/dawn optional.
- **Biomes:** every implemented weather in its home biome + one contrast biome (Meadow) + extremes:
  SnowyAlpine at noon, SunbakedDesert at noon, GloamfenMarsh at night, AutumnWoodland at dusk,
  Rainforest at noon storm, Coastal at dusk.
- **Minimum mandatory set (20 boards):**
  1. Meadow noon — clear (baseline)
  2. Meadow noon — drizzle, rain, storm (mid-flash, peak flash, post-flash)
  3. Meadow noon — wetness progression strip (dry → spotty → damp → soaked/puddles)
  4. Meadow dusk — rain + puddles/lantern glint
  5. Meadow night — rain + lanterns + fireflies
  6. Meadow dawn — fog bands
  7. GloamfenMarsh night — fog + fireflies + water rings
  8. SnowyAlpine noon — light snow + snow-cover stages strip (4 stages)
  9. SnowyAlpine night — snow + moonlit flakes
  10. SnowyAlpine noon — blizzard
  11. SunbakedDesert noon — shimmer + dust devils + sand streak
  12. SunbakedDesert noon — rare rain on hot sand (steam/splash behavior decision)
  13. AutumnWoodland dusk — gusty leaves + drizzle
  14. EmeraldMeadow morning — blossom petals
  15. Rainforest noon — downpour over water (rings vs terrain splashes)
  16. HighlandRock noon — storm with lightning + wind
  17. BorealTaiga noon — sleet / mixed precipitation
  18. Coastal dusk — sea fog + gale
  19. Zoom extremes: Meadow rain at 0.5× and 2.0× camera zoom
  20. Lightning frame strip: 8 bolt frames + exposure curve graph frames (2/8/2-style cadence) and
      lightning in clear vs storm to check contrast

- **Motion strips:** 4-frame step strips at the game's hold rates for splashes (terrain/water), rings,
  snow sway, leaf tumble, fog drift, bolt envelope; a 6–12 s contact sheet for rain and a 20 s sheet
  for wetness/snow accumulation to check pacing.
- **Transition strips:** clear → cloudy → rain → storm at 0.5 s intervals; rain → clear with drying;
  snow → thaw.

### 8.2 What to inspect (checklist)

- **Silhouette first:** fill the frame black/white in an image editor or threshold — can you still read
  the player, the building, the tree trunks, the water edge, and the HUD? Is the outline still umber
  and unbroken at 1× and 3×?
- **Player legibility:** at 1×, find the explorer's head and feet within ~200 ms in every captured
  state; check the near-layer bubble isn't a visible hole.
- **Weather reads as itself, not noise:** squint test — rain looks like slanted strokes, snow like
  sparse drifting dots, fog like a pale air band, storm as darkened clouds, not static/speckle.
- **Palette drift:** mean luminance, HSV saturation and hue of the frame vs clear-day baseline; target
  rain/overcast midtones ~−15 to −30 % luminance and hue toward blue; snow not grey; no state shifts
  hue > ~15° globally except indigo-night.
- **Dither integrity:** no dither shimmer/crawl in a 2-frame-difference capture with camera pan; same
  4×4 grain/phase as cloud shadows; no moiré at 2×/3× window scaling.
- **World anchoring:** pan the camera 100 px between two frames: the same streak/flake should remain over
  the same ground patch (wrapping at the edge), not slide with the screen; splashes/puddles/leaves must
  not slide at all.
- **Terrain conformity:** puddles/snow sit on the terrace you see; none on vertical cliff faces or on
  water; splashes never under roofs/solids; no rain streaks below a roof edge.
- **Flash audit:** sample full-frame mean luminance per frame across storm strips; count changes
  > ~8–10 %; verify ≤3 flashes/s and ≥2.5 s gaps between clusters; outline pixels stay dark after flash;
  no HDR bloom on rain streaks; bolt core ≤ ~1.15 linear if bloom is used.
- **Light retention:** lantern/glowcap/campfire pools remain visibly warm in rain, snow, night and
  storm; lightning pool is cool, transient, quantized.
- **Zoom/readability at 0.5× and 2×:** density, streak width (=1 virtual px), no sub-pixel aliasing,
  puddle/leaf scale still believable.
- **Layering:** HUD crisp; fog behind UI; night tint affects fog but not rain (rain self-graded);
  fireflies visible above fog.

### 8.3 Common failure modes → fixes

| Symptom | Likely cause | Fix |
|---|---|---|
| Looks like TV static | too many drops, same length/speed, high contrast | lower count, 3 layers with speed/size/alpha separation, longer streaks, lower far-layer alpha |
| Rain is a grey sheet | opacity-driven intensity, additive/flat alpha veil | density-over-opacity; dithered multiply veils; 4-level alpha |
| Snow vanishes over snowy biomes | white on white | pale-blue rim (`#BFD8F4`), dim far flakes over bright ground, more mid-size flakes |
| Snow looks like rain | straight fast flakes, no sway/size hierarchy | S-curve sway, 2–3 size classes, slower fall, fewer |
| Fog is moving blobs | band contrast too high, alpha too high, big shapes | lower band contrast, 4-step dither, 2–3 bands only, halve alpha, or remove fog in dense scenes |
| Lightning makes outlines pale blue | additive/screen flash | curve-lift formula; move energy into bolt + quantized pool |
| Rain sticks to camera / player | UV hashing or player-spawned particles | world-cell hashing + wrap; in-world state |
| Puddles float on cliffs / cover water | flat overlay, no projection | decals at terrain height or relief-masked pass; exclude water/cliffs |
| Storm turns noon into night | cloud coverage + veil + wet multiply stacked too dark | cap cumulative midtone drop ~35–40 %; raise local light pools; reduce veil |
| Dither crawls/shimmer | UV-anchored Bayer or animated threshold | world-anchored `wpx`; step transitions at 4–8 Hz; same phase as atmosphere |
| Wetness has no pacing | wet mask tied directly to rain amount | lag state machine; spotty→even→puddle stages |
| Wastes frames | per-drop entities, screen-read every frame | cells in shaders; screen-read only flash/shimmer |

### 8.4 Automated checks worth adding

- State machine unit tests: wetness ramp/dry times, puddle threshold at 0.6, freeze below 0, snow
  4 stages, transition monotonicity; no cross-fade of precipitation.
- Shader/CPU numeric tests using the same formulas: flash envelope frame counts and max luminance
  delta against thresholds; cluster spacing; outline preservation under flash (assert outline color
  stays within ±8 per channel); wet multiply bounds (mid-tone luminance drop ≤ ~20 % at max wet).
- Determinism: same seed/time/intensity → identical frames (hash cells only).
- Density/readability metric: count bright pixels in a 40×40 window around the explorer; assert weather
  never raises that count beyond a threshold vs clear (player stays legible).
- Zoom matrix: cells-per-view at 0.5×/1×/2× within ±15 % of targets.
- Blending assertion: no weather material uses additive blending except the lightning core/pool
  uniforms and the local light pass.

### 8.5 Human playtest prompts (for the lead/user)

- "In heavy rain at noon, can you still read the explorer against the grass and the riverbank?"
- "Does the storm feel like the sky changed, or like a screen got darker?"
- "When the gust passes, do the trees, rain and leaves lean together? Does it travel across the view?"
- "Do puddles look like part of the ground (not stickers), and do they stay on the path/terraces?"
- "At night, is the rain beautiful or noisy? Do the lanterns still feel warm?"
- "Do you ever see rain inside a roof/gazebo, or splashes on top of water instead of rings?"
- "Does snow settle gradually? Can you still see the grass and paths at full cover?"
- "Any moment when the screen flashed more than you expected or hurt to watch?"

---

## 9. Suggested build order & open decisions

**P0 (a complete rain story):** weather state machine + SkyState cloud/wind targets; wet ground tint
(z 0.05) with 3-stage wetness (spotty → damp → soaked); Engraved rain (3 layers) + wind-aligned slant; terrain/water splashes
and 3/5/7/9 px dashed rings; storm cloud tint + overcast veil; puddles (standing water after 0.6 wetness);
day/dusk/night token mixing.
**P1 (storm & fog):** lightning (bolt glyph + curve-lift flash + quantized pool + cadence guard +
Reduce flashes setting); dithered fog bands (z 4.9) with marsh/alpine tints; transition dithering.
**P2 (snow & wind life):** snow flakes (3 sizes, sway, rim), 4-stage snow cover on up-facing ground,
temperature-based rain/sleet/snow; leaf/petal/needle dyed dither cells driven by existing gust field.
**P3 (biome flavor):** desert shimmer + dust devils + sand veil; blizzard haze; coastal gale; optional
aurora (sky/water only).

**Open decisions for the lead:**
1. Puddles/snow decals: dedicated weather decal system at terrain height vs. extending the terrain
   painter/biome snow ramps. (A hybrid is fine: tint/mask overlay + shader cells.)
2. Storm darkening: extend `CloudShadowUniforms` with a storm tint and drive coverage in `SkyState`
   (recommended, reuses the 4.3 layer) vs. a separate overcast quad.
3. Lightning flash: screen-reading lift quad (measured outline-safe) vs. capped additive approximation;
   if screen-read is unacceptable, localize the flash further (bolt/pool) and keep the screen portion
   ≤0.05 additive for 2 frames.
4. Weather scope: one global weather state plus biome flavor, or per-region weather (rain cells follow
   region/biome masks). Start global; region masks are a follow-up.
5. Accessibility: confirm the three settings (Reduce flashes / Reduce intensity / Weather off) and
   where they live in the controls/HUD.
6. Whether rain sound/thunder timing is in scope now (the visuals should still schedule thunder delay
   even if sound lands later).

---

## 10. Sources & evidence index

**Local repository (read-only inspection):**
- `docs/art-direction.md` — outlines/palettes, grass ramps, FX ring stages, ambient-FX-not-requested rule
- `docs/painterly-style-brief.md` — lighting/hue-shift language
- `src/smooth_terrain/runtime.rs:86-101` — 480×270 view, zoom levels
- `src/smooth_terrain/shaders/atmosphere.wesl` — world-anchored Bayer, 6-band light pools, optional grade
- `src/night_tint.wesl` — dusk/blue-hour/night colors and alpha
- `src/smooth_terrain/sky.rs`, `src/sky_pass.rs` — sky/cloud/day-night stack, z constants, cloud defaults
- `src/smooth_terrain/shader_fx.rs` — overlay z values, wind controls, multiply blend template, cloud modes
- `src/smooth_terrain/shaders/cloud_shadow.wesl` — cool multiply tint, 4-level Bayer
- `src/smooth_terrain/shaders/foliage_sway.wesl:116-138` — wind vector, gust field
- `src/smooth_terrain/fx.rs` — per-biome FX palettes, water splash colors, snow/mist ambient seeds
- `src/smooth_terrain/relief.rs:5-8, 222` — relief view texture channels (height/gloss/kind/elevated)
- `src/smooth_terrain/water_world.rs:62` — water z 0.15
- `README.md:139` — HDR, tonemap, bloom threshold 1.02

**Games / code analyses / talks:**
- Stardew Valley decompiled `Game1.cs` (Dannode36) — rain draw, update loop, snow draw, camera compensation:
  https://github.com/Dannode36/StardewValleyDecompiled/blob/main/Stardew%20Valley/StardewValley/Game1.cs#L13949-L13956
- frameadvance — A Link to the Past colour math, rain/fog overlays and lightning cadence:
  https://frameadvance.net/techniques/color-math
- White_Pointer Gaming — Chrono Trigger VFX breakdown (SNES colour math in weather):
  https://www.youtube.com/watch?v=JLONKDud51k
- Chrono Compendium — 2300 A.D. (dark clouded atmosphere, wind): https://chronocompendium.com/wiki/index.php/2300_A.D.
- Game Developer — Eastward creators interview (3D engine/2D perspective, shader lighting, fog layers):
  https://www.gamedeveloper.com/art/eastward-s-creators-share-insights-on-making-pixel-art-adventures
- Sea of Stars press kit (dynamic lighting/custom pipeline): https://sabotagestudio.com/presskits/sea-of-stars
- Sea of Stars — Wikipedia (fixed isometric 2D pixel presentation): https://en.wikipedia.org/wiki/Sea_of_Stars
- IGN — Octopath Traveler II Castti Chapter 4 (poisonous purple rain as a battle state):
  https://www.ign.com/wikis/octopath-traveler-2/Castti_-_Chapter_4 ; Octopath Traveler Wiki — Trousseau
  battle (rain grows stronger at 50 % HP): https://octopathtraveler.fandom.com/wiki/Trousseau/Battle
- terraria.wiki.gg — Rain (three intensities, dimmer light, cloud cover, blizzards): https://terraria.wiki.gg/wiki/Rain
- Fields of Mistria Wiki — Weather (state ladder, storm/blizzard, petals/leaves): https://fieldsofmistria.wiki.gg/wiki/Weather
- Touriantourist blog — Minish Cap rain only atop eastern Mt. Crenel, night/weather changes:
  https://touriantourist.blogspot.com/2024/06/echoes-of-wisdom-night-and-weather.html
- GameFAQs — The Legend of Zelda: The Minish Cap walkthrough (rain drops hurt on Mt. Crenel):
  https://gamefaqs.gamespot.com/gba/920670-the-legend-of-zelda-the-minish-cap/faqs/63737
- Riot Games — League VFX Style Guide (gameplay first, visual noise; archived):
  https://web.archive.org/web/20260524210202/https:/nexus.leagueoflegends.com/en-us/2017/10/dev-leagues-vfx-style-guide
- GDC — Art Directing VFX for Stylized Games: https://www.youtube.com/watch?v=x30j-PUN1G4
- GDC — Critiquing Game Visuals: Common Problems and How to Solve Them: https://www.youtube.com/watch?v=Dm24XyRPMwg
- GDC — The VFX of Diablo (gameplay communication pillars): https://www.youtube.com/watch?v=YPy2hytwDLM

**Craft tutorials / breakdowns / asset conventions:**
- Pixel Paw Productions — Pixel Art Rain That Soaks In (wetness staging, 1 px streaks, rings, splashes, fog
  removal, reflections/perf): https://pixelpawproductions.com/devlog/pixel-art-rain-snow-weather/
- Pixel Paw Productions — Simulating Wind for Rain, Snow and Trees: https://pixelpawproductions.com/devlog/pixel-art-wind-simulation/
- t3ssel8r — Pixel Art Rain Shader (layering quote): https://www.youtube.com/watch?v=ony4o3E0J20
- YuzuKikaku — Pixel Weather FX Vol.1 (effect taxonomy, state table, 16/32 px native sizes):
  https://yuzukikaku.itch.io/pixel-weather-fx-vol1
- Pangaman Studios — Squall (2–4 depth layers, alpha 0/85/170/255, ordered-dither fog, 8-frame bolts,
  6-frame splashes, 12-frame ripples, 6-frame snow puffs): https://pangamanstudios.itch.io/squall-weather-fx
- Pixor — How to make pixel art snow (flake sizes/speeds/S-curve, 5-color snow, blue/lilac shadow, rim
  over snow; rain 2–4 px streaks): https://pixor.art/learn/pixel-art-snow
- Dimension Almios — How to make a heat haze shader in Godot 4 (screen-read shift, rising noise, pixel
  snap, fade masks, strength guidance, backbuffer caveat):
  https://dimensionalmios.github.io/guides/godot-4-heat-haze-shader
- Yoshi's Island Shimmer / Heat Haze distortion (Godot Shaders): https://godotshaders.com/shader/yoshis-island-shimmer-heat-haze-distortion
- CLIP STUDIO TIPS — How to Draw Water Surfaces for Backgrounds (puddle silhouette, darker ground + hint
  of blue, reflection compression, dark outline, omit outline in heavy rain):
  https://tips.clip-studio.com/en-us/articles/11217
- Carrie Lewis — How to Draw a Wet Street (wet = darker): https://carrie-lewis.com/how-to-draw-a-wet-street
- Thinklab Moodlight (four time-of-day moods incl. Rainy Night / Misty Dawn, 6 parallax layers):
  https://thinklab.itch.io/thinklab-moodlight
- Saint11 — pixel art articles (shading, anti-aliasing/banding): https://saint11.art/pixel_art_articles/article4

**Accessibility:**
- Xbox Accessibility Guideline 118 — Photosensitivity (flash definition, failure criteria, mitigations):
  https://docs.xbox.com/build/game-principles/accessibility/xag-deep-dives/xag-118-photosensitivity
- MDN — Web accessibility for seizures and physical reactions (≤3 flashes/s consensus; 5–30 Hz):
  https://developer.mozilla.org/en-US/docs/Web/Accessibility/Guides/Seizure_disorders
- W3C — Understanding SC 2.3.1 Three Flashes or Below Threshold:
  https://www.w3.org/WAI/WCAG22/Understanding/three-flashes-or-below-threshold.html

**Palette references:**
- Lospec — rainy afternoon (10 colors, rain/lush): https://lospec.com/palette-list/rainy-afternoon
- Lospec — Night Rain (8 colors): https://lospec.com/palette-list/night-rain
- Lospec — rain palette tag: https://lospec.com/palette-list/tag/rain

---

*Prepared by research-art for the weather lane. Source files were not modified. Suggested constants are
starting points: the final authority for palette, outline and pixel rules remains
`docs/art-direction.md`.*
