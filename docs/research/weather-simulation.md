# Dynamic Weather Simulation Core — Research & Recommendations

Status: research / design proposal, 2026-12-28. Scope: simulation design only (no code written).
Audience: implementers of the weather core, sky/atmosphere, world life and audio.
Companions: `docs/biome-blending.md` (biome hand-over widths), `src/smooth_terrain/sky.rs`, `src/sky_pass.rs`,
`crates/terrain_smooth/src/biome.rs`, `crates/terrain_smooth/src/field.rs`.

All external claims are linked inline; all URLs were retrieved on 2026-12-28. Numbers marked
**"model check"** are from a throw-away Python simulation run for this document (the recommended
ladder + dwell + palette formulas) — they are targets, not engine facts.

---

## 0. TL;DR — the recommended core

Build the weather as **three layers around one small state object**:

1. **Climatology (stateless).** The nine-biome blend the terrain already computes
   (`biome_weights_coupled(t, m, e, steep, water_table)`, 100–250 px hand-over bands) doubles as the
   **weather palette mixer**. Every biome carries a table of weather roll weights; the local palette is
   the weighted sum. No hard cuts anywhere, and no biome switch in weather code.
2. **Synoptic schedule (stateless, hashed).** A global "air mass" state changes on **time slices of
   300 s = one in-game day** (the current `day_length_secs`). Each slot's state, intensity and dwell
   come from a hash of `(seed, slot)`. States live on a small **weather ladder** (Clear → Fair →
   Overcast → Drizzle → Rain → Storm, plus Mist/Fog, Snow and Wind). This is the Valheim / Breath of
   the Wild / Stardew pattern: deterministic, forecastable, save-tiny.
3. **Moving fronts (phase 2).** Storm/rain/fog systems are blobs on a lattice **in wind-advected
   coordinates** (`q = p − ∫wind dt`), so they drift downwind, arrive visibly and leave — stateless
   and infinite-world safe. The synoptic state sets which kinds of fronts may spawn.

Local resolution turns the shared synoptic state into a biome-appropriate look: "Precip" becomes
drizzle in the meadow, downpour in the rainforest, snow above the alpine line, virga in the desert;
"Storm" becomes a thunderstorm only when the local air is warm and the day is in the afternoon
window. **Crossing a biome border never changes the regime — only the type/intensity** (smoothed
over ~10 s), so a storm follows you from meadow into rainforest rather than snapping.

Tiny persistent ledger: wetness, snow cover, temperature/humidity memory, current/next transition,
last few states for anti-repetition, advection accumulator. Everything else is derived. Target save:
~80–150 bytes per slot, versioned.

Recommended starting numbers (all justified in §4–§6):

| Knob | Value |
|---|---|
| Weather sim rate | 10 Hz fixed step (0.1 s ticks); render interpolates |
| Synoptic slot ("era") | 3000 ticks = 300 s = 1 game day |
| Spell dwell | 1–5 eras; overall mean ≈ 11–13 min (model check) |
| State blend | 30–60 s (clear↔fair 30 s, fair→overcast 45 s, rain→storm 20 s, any→clear via overcast 90–150 s) |
| Parameter smoothing | cloud τ 25 s, precip τ 10 s in / 16 s out, wind τ 5 s, gust τ 1.2 s, fog τ 20 s, temp τ 300 s |
| Wetness | soak τ 8 s (visibly wet in ≈15–25 s); dry linear, full dry in 3–5 min in sun/wind |
| Biome palette | §6 table (roll weights) + climate anchors |
| Base wind | reuse `SkyState.cloud_wind` direction; speed `0.5–2.0×` the current 7.4 px/s; gusts 4 octaves |
| Front advection | `cloud_wind × 2.5` ≈ 18 px/s (crosses a 480 px view in ≈26 s) |
| Meadow time share | Clear+Fair ≈ 64 %, Overcast 14 %, Mist 5 %, precipitation 13 %, Storm 1.4 %, Wind 2 % (model check) |

Cozy defaults: storms are rare events (baseline ≈ one 5–10 min storm every ~4–12 h of play in wet
biomes and rarer in dry ones; §6.3 shows
how to make them 2–4× more frequent if a showcase needs it), no damaging lightning, no weather
hazard that can kill, clear/fair is the majority mood, and every change is telegraphed by clouds
and wind before rain starts.

---

## 1. What the repo already has (and the seams to use)

Facts verified in-tree:

| Existing thing | Value / API | How weather should use it |
|---|---|---|
| `SkyState` (`src/sky_pass.rs`) | `time_of_day` 0..1 (0 midnight, 0.25 sunrise, 0.5 noon, 0.75 sunset), `day_length_secs = 300`, `auto_cycle`, `cloud_coverage = 0.53`, `cloud_wind = (7.0, 2.5)` px/s, `cloud_time`; `sun_dir()`, `day_factor()`, `night_factor()`, `twilight_factor()` | Drive `cloud_coverage` and `cloud_wind` from the weather resource every fixed step; use `time_of_day` for all diurnal coupling. Weather durations must be in real seconds (ticks), never in "days". |
| Sky / cloud-shadow passes (`src/smooth_terrain/sky.rs`) | Cloud shadow map re-rendered at 20 Hz unless inputs jump (`Δcoverage > 0.02`, `Δwind > 0.05`); night tint; fireflies at night | Weather ramps are far slower than these thresholds, so no redraw thrash. Cloud cover and wind consistency carry the whole sky. |
| Day/night | 300 s day = 5 min; 1 in-game hour = 12.5 s | Weather slots at 1 game day each; fog/storm windows keyed to `time_of_day`, not to weather duration. |
| Movement | `WALK_SPEED = 68`, `SPRINT_SPEED = 104` px/s; view 480×270, zoom 0.5–2×; `TILE_PX = 256` | A 480 px view is 7 s of walking; weather must be slower than that. Front speeds 8–24 px/s are visibly moving but never "pop". |
| Biomes (`crates/terrain_smooth/src/biome.rs`) | 9: Emerald Meadow, Autumn Woodland, Boreal Taiga, Snowy Alpine, Gloamfen Marsh, Sunlit Savanna, Sunbaked Desert, Rainforest, Highland Rock | Palette keys. `biome_weights_coupled` already returns soft weights; reuse, don't reclassify. |
| Climate | `SmoothTerrain::climate_point(x,y)` → `(temperature, moisture)` 0..1 on an 8 px lattice; `climate_and_elev_at` → `(t, m, elev)`; `water_table`, `steep` inside the crate | Palette mixing, temperature resolution, snow line, coast/wet flags. |
| Biome blending | `CLIMATE_BAND = 0.028`, `WHITTAKER_SIGMA = 0.045`, `ELEV_BAND = 0.110`; measured blend bands 144–224 px (`docs/biome-blending.md`) | Weather target changes across borders are already spread over ≈150–250 px; add ~10 s smoothing and never switch regime at a border. |
| Wind hooks | `TerrainFxConfig.wind_strength` (default 1.0, 0–3), `wind_gust` uniform currently `0.65 + 0.35·sin(0.45 t)`; shaders `foliage_sway.wesl`, `sprite_shadow.wesl`, `sprite_reflection.wesl` share the same wind formula; `water_world.rs` reads `sky.cloud_wind` | Feed `wind_strength` and a new weather `gust` into the existing `time_and_wind` vec4; front advection shares `cloud_wind` so clouds, foliage and storms move together. |
| Water | `water_world.rs` mirrors `sky.cloud_wind`/`cloud_time` into the sim and reflections | Add precip-driven ripple intensity uniform; wetness affects ground/foliage shading later. |
| Fireflies | Visible at dusk/night, pool of 192, deterministic cell hash | Suppress/dim when precip > 0.2 or wind > 0.8 (they still read as a clear-night reward). |

No weather, wetness, fog-density or precipitation code exists yet — this is a greenfield resource.
There is also no audio layer wired into the terrain bin yet, so audio hooks are optional until one exists.

---

## 2. What shipped games actually do

The single most useful finding: **almost nobody runs a free-form atmospheric simulation.** The
games that "feel" dynamic run a *small discrete weather state machine* (data-driven states, weighted
by region/biome), keep states for minutes, and smoothly interpolate a handful of continuous
parameters. Continuous fields appear where regional flavour or visuals demand it (BotW climates,
RDR2 microclimates, Sea of Thieves' roaming storm). A hybrid is the state of the art.

### 2.1 Comparison table

| Game | Model | Concrete mechanics & numbers | Why it feels good / lesson |
|---|---|---|---|
| **Minecraft** | Two independent global timers (rain, thunder) → booleans; visual level ramps | Rain on 12,000–24,000 ticks (10–20 min), off 12,000–180,000 (10 min–2.5 h); thunder on 3,600–15,600 ticks (3–13 min), off 12,000–180,000; visible thunderstorm = overlap of both flags; rain/thunder levels move ±0.01/tick (5 s fade), rain "on" above level 0.2; lightning 1/100,000 per loaded chunk per tick; biome temp < 0.15 → snow, > 0.15 → rain, temp falls 0.0016/block above Y=64; sleeping resets the cycle. ([Technical Minecraft Wiki](https://techmcdocs.github.io/pages/GameTick/Weather/), [Minecraft Wiki – Weather](https://minecraft.wiki/w/Weather), [Thunderstorm](https://minecraft.wiki/w/Thunderstorm), [Tick](https://minecraft.wiki/w/Tick), [Biome temperature](https://minecraft.fandom.com/wiki/Biome?oldid=1928584), [independent-timer port notes](https://raw.githubusercontent.com/tachyne/tachyne-world/85133967041baf77de3ae92f30a8f1b2b57d99f8/internal/server/weather.go)) | Long dry baseline + short, rare storms; global field + local biome conversion (rain here = snow there) is cheap and reads as regional. Weaknesses: one global state (no fronts), no spatial blending, thunder is noisy. |
| **Skyrim** | Data-driven records: region **CLMT** (weather list with chance % + condition) → **WTHR** param records; transitions use the new weather's `Trans Delta` | CLMT entry = `{WTHR, chance 0–100, global}`; WTHR has wind speed 0–1, wind dir 0–360 + range 0–180, Trans Delta 0–0.25, precipitation fade-in/out 0–1, thunder fade-in/out + frequency (255 low → 15 high), flags Pleasant/Cloudy/Rainy/Snow/Always-Visible/Follows-Sun, per-time-of-day colors. Region tables are a few dominant weathers plus variants (Coast: `SkyrimFogCO` 50; Mountains: `SkyrimOvercastSnow` 70, `SkyrimStormSnow` 20, `SkyrimClearSN` 20). ([UESP WTHR](https://en.uesp.net/wiki/Skyrim_Mod:Mod_File_Format/WTHR), [CLMT](https://en.uesp.net/wiki/Skyrim_Mod:Mod_File_Format/CLMT), [SetWeather / Trans Delta](https://cs.uesp.net/wiki/SetWeather), [STEP region tables](https://stepmodifications.org/wiki/SkyrimSE:Weather_Reference)) | Region identity comes from **chance tables**, not simulation; transitions, fades and thunder cadence are per-weather data, so weathers feel authored. Mods (e.g. Cathedral) further add seasonal chance shifts. Lots of hand-authoring; 20+ weather records. |
| **Zelda: BotW** | **20 climates** (94 map areas) × **9 weather types**; a deterministic **6-slot schedule per day (4 in-game hours per slot)**; per-climate rate tables; day/night "clear lock" flags; climate chosen by camera position with a blend progress | Types: BlueSky, Cloudy, Rain, HeavyRain, Snow, HeavySnow, ThunderStorm, ThunderRain, BlueskyRain. Code defaults for per-climate rates (init values before per-climate overrides): 60/20/15/5/0 out of 100 for BlueSky/Cloudy/Rain/HeavyRain/Storm (max 60/20/20/20/20); `getWeatherForTimeBlock0..5(climate)` for 0–4, 4–8, 8–12, 12–16, 16–20, 20–24 h; day/night lock-to-clear; weather type timer = 4; wind direction/power and altitude-banded day/night temperatures are per climate. Weather changes every 4 in-game hours (= 4 real minutes in BotW, where 1 game minute = 1 real second); the HUD weather gauge shows 3 icons — current + next two 4-hour slots (12 h ahead). ([HUD guide](https://www.neoseeker.com/the-legend-of-zelda-breath-of-the-wild/walkthrough/HUD)) ([ZeldaMods WorldMgr](https://zeldamods.org/wiki/WorldMgr/en), [zeldaret/botw worldManager.cpp](https://github.com/zeldaret/botw/blob/18351561ff0746c9c071b7edf49ea8a9954d6934/src/KingSystem/World/worldManager.cpp), [stats video](https://www.youtube.com/watch?v=KVpClHn4hw8), [climate/area count](https://gamertagmythras.com/blog/zelda-breath-of-the-wild/botw-weather-temperature-guide)) | Slot schedule ⇒ **forecast the player can trust**; climate ⇒ strong regional identity (Hebra always cold/snowy, desert dry); weather has *mechanics* (rain makes climbing slippery, lightning seeks metal, rain puts out fire) so it's not decoration. (Design context: [GDC 2017 talk](https://www.gdcvault.com/play/1024562/Change-and-Constant-Breaking-Conventions-with-The-Legend-of-Zelda-Breath-of-the-Wild), [GDC summary](https://www.thumbsticks.com/gdc-17-breath-of-the-wild-science-lies/).) |
| **Zelda: TotK** | Same climate + forecast architecture as BotW, retuned shorter | Weather changes every 3 in-game hours (= 3 real minutes); forecast sits beside the minimap; temperature gauge follows the same rules; some areas keep a stable/locked climate. ([GameWith](https://gamewith.net/zelda-totk/article/show/38933), [Samurai Gamers](https://samurai-gamers.com/zelda-tears-of-the-kingdom/weather-changes-and-effects), [Zelda Wiki – Stable Climates](https://zeldawiki.wiki/wiki/Stable_Climates)) | Shorter slots than BotW's 4 h give a livelier rhythm while keeping the trustworthy forecast. Reinforces that slot + climate + forecast is the series' durable recipe. |
| **RDR2 / GTA V** | GTA V: ~9 global states (extra sunny, clear, clouds, smog, foggy, overcast, rain, thunder, clearing). RDR2: **22 states** and **regional microclimates**, explicit transition seconds, persistent wetness/mud | RDR2 types: blizzard, clouds, drizzle, fog, groundblizzard, hail, highpressure, hurricane, misty, overcast, overcastdark, rain, sandstorm, shower, sleet, snow, snowlight, sunny, thunder, thunderstorm, whiteout, snowclearing. Transition calls take seconds (community example uses 15 s). Snow in the mountains while Saint Denis is sunny; mud, footprints and wet ground persist. ([RDR2 weather list + transition example](https://raw.githubusercontent.com/femga/rdr3_discoveries/master/weather/weather_types.lua), [GTA V/RDR2 overview](https://zerocade.in/guides/how-game-weather-works-gta-6-microclimates-explained), [Digital Foundry sky analysis](https://digitalfoundry.net/articles/digitalfoundry-2018-red-dead-redemption-2-tech-analysis), [SIGGRAPH 2019 "Creating the Atmospheric World of RDR2"](https://www.youtube.com/watch?v=9-HTvoBi0Iw)) | Many distinct states give nuance (drizzle vs shower vs mist vs haze); aftermath sells it. Community weather mods complain vanilla cycles **too fast** and want build-up/telegraphing ([Realistic Weather](https://nexusmods.com/reddeadredemption2/mods/10004)) — evidence for our anti-whiplash rules. |
| **Valheim** | One **global environment roll per period**; biome-specific weighted environment tables; seeded by period index so it's deterministic; short smooth blends | Decompiled `EnvMan`: env blend 2 s, wind blend 5 s, wetness blend 15 s; wind = 4 octaves with periods 10/5/2.5/1.25 s, direction + intensity sums; env period seeded `Random.InitState(sec / environmentDuration)` and re-rolled only when period/biome changes. Measured re-roll interval ≈ **666 s**; Meadows: Clear 86.2 %, Rain/Misty/Thunder Storm/Drizzle 3.45 % each; Clear wind 10–60 %, Rain 50–100 %, Mist 10–30 %. ([decompiled EnvMan](https://raw.githubusercontent.com/Vapok/BetterSleepBruh/main/EnvMan.cs), [666 s measurement](https://reddit.com/r/valheim/comments/qepzf0/weather_system), [biome weather/wind table](https://valheimdb.com/weather), [Meadows table](https://valheim.gaming.tools/biomes/meadows)) | Cheap regionality: one shared roll, each biome maps it to its own weather. Deterministic seed makes forecasts (and server-side tools) trivial. Octave wind + separate wetness smoothing makes a very small number of states look alive. |
| **Stardew Valley** | **One weather state per whole day**, rolled at day rollover (`weatherForTomorrow`), with seasonal odds, forced dates and exceptions; 1-day TV forecast | Classic base rain odds: Spring 18.3 %, Summer 12.6 %, Fall 18.3 % (winter snow); Summer 13 and 26 are always storms; year-1 Spring 3 rain; day 1 of each season and the first 4 days of a save are forced sunny; Ginger Island rain 24 %; rain totem forces tomorrow's rain; 1.6 moved the odds into ordered data conditions ("first matching WeatherCondition wins"). ([decompiled Game1.cs](https://raw.githubusercontent.com/Dannode36/StardewValleyDecompiled/main/Stardew%20Valley/StardewValley/Game1.cs), [LocationWeather.cs](https://raw.githubusercontent.com/Dannode36/StardewValleyDecompiled/main/Stardew%20Valley/StardewValley.Network/LocationWeather.cs), [Modding:Weather data](https://stardewvalleywiki.com/Modding:Weather_data), [Weather chances](https://assortedmeeples.com/when-does-it-rain-in-stardew-valley), [wiki](https://stardewvalleywiki.com/Weather)) | Daily granularity + forecast + player agency = cozy trust. "Tomorrow" is a promise; weather is never a jump-scare. |
| **RimWorld** | `WeatherDef` records + weighted biome commonality; one map-wide weather at a time; interpolated transition between last/current | Decompiled notes: `WeatherManager.TransitionTicks = 4000` (≈67 s) with a lerp factor across rain/snow/sand rate, wind speed factor/offset, move speed, accuracy and range multipliers. `WeatherDecider`: weighted pick from `BiomeDef.baseWeatherCommonalities`; filter chain removes immediate repeats, out-of-temperature-range weather, bad weather in the first 8 days, rain under "prevent rain" conditions; large fires multiply rain-weather weight ×15; maps start clear and event weather ends back at Clear. Wind ranges 0–150 %; weather overlays pan in two world directions; weather modifiers apply to accuracy/movement. ([RimWorld Wiki – Environment](https://rimworldwiki.com/wiki/Environment), [decompiled notes](https://raw.githubusercontent.com/RunningBugs/rimworld-RimModNotes/main/80-TheSeaExpansion/docs/research/chunk-29.md)) | A written **rule chain** (repeat ban, temperature filter, first-days grace, fire pity) is easy to reason about and tune; weather that changes stats feels systemic; always returning to Clear gives a calm baseline. |
| **Death Stranding** | Forecast-driven regional hazard zones (Timefall), ebb and flow by area, forecast unlocked through a deliverable Weather Station | Timefall rains age cargo/equipment/vehicles; some zones are tied to orders so cannot be skipped; otherwise they ebb and flow; the weather map/forecast is the planning tool. ([IGN – how to check weather](https://ign.com/wikis/death-stranding/How_to_Check_the_Weather), [IGN – Timefall shelters](https://ign.com/wikis/death-stranding/How_to_Stop_Timefall_Rain_and_Snow_-_How_to_Unlock_Timefall_Shelters,_How_do_Timefall_Shelters_Work), [GameSpot – how Timefall works](https://gamespot.com/articles/death-stranding-timefall-guide-how-weather-works-a/1100-6471005/), [Order 27 / Weather Station](https://deathstranding.fandom.com/wiki/Order_No._27:_Chiralium_Gauge_Delivery:_Weather_Station)) | Weather as **routing/logistics** is its own pleasure; the forecast is diegetic. Not about simulation — about consequence and planning. |
| **Sea of Thieves** (bonus) | One **always-present roaming storm** whose edge is light and centre heavy; no fixed route; lightning inside | Storm visible from afar, heavy rain/wind/waves, lightning/thunder; community discussion confirms no regular pattern. ([wiki](https://seaofthieves.wiki.gg/wiki/Storm), [Inn-side Story #16: Storms](https://www.youtube.com/watch?v=v7DgXtX2rXk), [GDC 2019 tech art](https://www.youtube.com/watch?v=KxnFr5ugAHs)) | A single well-telegraphed moving cell can carry an entire "dynamic weather" fantasy; you can see it coming. |
| **The Long Dark** (bonus) | Weather rolled every few hours (community reports 2–4 h depending on variability); conditions clear/sunny/foggy/windy/blizzard | A 2015 overhaul explicitly targeted *smoother transitions in and out of weather states* and *more consistent visual clues for incoming bad weather*. ([PC Gamer](https://www.pcgamer.com/uk/the-long-dark-update-adds-new-region-and-improved-but-no-less-lethal-weather), [wiki](https://thelongdark.fandom.com/wiki/Weather), [community timing](https://reddit.com/r/thelongdark/comments/9eqty3/interval_between_blizzards)) | Even a survival game with harsh weather invests in telegraphing and ramp quality, not state count. |
| **Horizon Forbidden West** (bonus) | Visual showcase: real-time volumetric superstorms (lightning, vortex-like cells) | GDC 2022 talk and slides describe the storm systems; the weather is authored spectacle rather than a player-facing simulation. ([GDC session](https://schedule.gdconf.com/session/the-real-time-volumetric-superstorms-of-horizon-forbidden-west/882647), [slides](https://media.gdcvault.com/GDC+2022/Speaker+Slides/TheReal-timeVolumetricSuperstormsOfHorizonForbiddenWest_Schneider_Andrew.pdf)) | For a pixel RPG: borrow the *payoff structure* (darkening → wind → first drops → crescendo → clearing), not the rendering budget. |

### 2.2 The recurring pattern

- **Discrete regimes for identity/UI/audio, continuous parameters for smoothness.** Every game above
  does this; purists who rely on Markov chains alone still map each state to a parameter vector.
- **Persistence is the #1 feel lever.** Minecraft's 10 min–2.5 h dry spells, Valheim's ~11 min roll,
  Stardew's whole-day states, RimWorld's always-return-to-Clear. Short random states feel like a
  screensaver; long states + rare transitions feel like climate.
- **Telegraphing beats surprise.** Clouds and wind lead rain; The Long Dark and RDR2 modders
  deliberately slow the cycle. Our staging of lead/lag time constants (§4.3) is this lesson applied.
- **Regional mapping from a shared system** (Minecraft biome temp, Valheim biome tables, BotW
  climates, RimWorld biome commonality) is much cheaper than simulating regional atmospheres, and
  breaks the "rain follows the camera" illusion.
- **Forecast is a feature, not a leak.** BotW's 3-slot forecast, Stardew's TV, Valheim's seed-derived
  period. In a cozy game the player should be able to plan a walk around the rain.
- **Weather needs stakes to be remembered** (BotW climbing/lightning, Stardew crops/fishing, RimWorld
  accuracy/move speed, Death Stranding cargo). For a cozy sandbox, stakes can be soft: wet grass,
  puddles, fireflies hiding, fishing/forage bonuses, pattern-reading, gorgeous storms — but at least
  *some* should be systemic.

---

## 3. Choosing the state model

### 3.1 Options considered

| Option | Pros | Cons | Verdict |
|---|---|---|---|
| A. Discrete FSM + smooth parameter blend (single global) | Simple, exact, tiny save; matches Minecraft/RimWorld/Valheim | No regional fronts; weather silently teleports across the map | Baseline; keep as v1 |
| B. Pure continuous fields (pressure/humidity/cloud noise advected by wind) | Looks organic, "simulation" feel; infinite variety | Hard to name/forecast/author; thresholds still create states; tuning opaque; hard to test; overkill for pixel art | Not alone; use only for front placement/prevailing wind |
| C. Per-region semi-Markov weather cells (hash-based) | True regional variety; infinite-world safe; forecast per cell | More moving parts; border between cells needs blending; states must be revealed gradually | **Recommended layer** (as synoptic schedule + fronts) |
| D. BotW/Valheim time-slot schedule (stateless hash per slot) | Deterministic, replayable, free forecast, no RNG drift, perfect for saves | On its own, changes every slot everywhere; needs climate mapping and fronts for richness | **Recommended base** |
| E. Stateful semi-Markov simulation with seeded RNG | Natural dwell distributions, pity rules easy | RNG state ordering fragile for determinism; harder to forecast; more save state | Acceptable v1 if kept pure-step and tiny |

**Recommendation: D + B-lite + C (phase 2), with semi-Markov dwell (duration-aware, not memoryless).**
Why semi-Markov rather than plain Markov: a first-order Markov chain has geometric dwell times and
therefore too many very short and unrealistically long runs; weather generators and rainfall
modelling literature explicitly move to duration-aware/semi-Markov models for this reason
([Wilks & Wilby 1999 review](https://perso.univ-rennes1.fr/valerie.monbet/doc/Wilks&Wilby.pdf),
[semi-Markov circulation patterns, 1991](https://www.sciencedirect.com/science/article/pii/002216949190170M),
[2015 stochastic weather generator overview](https://numdam.org/item/JSFS_2015__156_1_101_0.pdf),
[duration-augmented binary Markov chain, 2026](https://arxiv.org/html/2605.20399)). In a game this
matters concretely: without a minimum dwell, "Clear" flickers; without a cap, one rainy spell eats
the session. Semi-Markov = explicit `min/max dwell per state` + a transition matrix/rule set.

A recent real-time graphics paper also argues for exactly this hybrid (state transitions + continuous
parameters) over "simple random transitions between fixed conditions":
[Hybrid Weather Simulation System for Real-Time Rendering (CESCG 2026)](https://cescg.org/cescg_submission/hybrid-weather-simulation-system-for-real-time-rendering).

### 3.2 The recommended weather state set (9 labels)

Roller states; all are universal across biomes (weights can be 0), and temperature resolves the
"precipitation" ones at the player:

`Clear`, `Fair`, `Overcast`, `Mist`, `Drizzle`, `Rain`, `Storm`, `Snow`, `Wind`

Resolved presentation (UI/audio/particles), derived at runtime:

- `Drizzle`/`Rain` + local T < 0.8 °C → **Snowfall**; 0.8–2.5 °C → **Sleet / wet snow**; > 2.5 °C → **Rain**.
- `Snow` state always resolves as snow; combined with `Wind` strength ≥ 1.0 and precip ≥ 0.65 it
  displays as **Blizzard** (label only, not a separate roller state).
- `Storm` + convective gate (warm + afternoon, §4.4) → **Thunderstorm**; otherwise heavy rain/snow squall.
- `Mist` + low wind → **Mist/Fog**; `Mist` + warm dry → **Haze** (visual).
- `Wind` + hot dry → **Dust-whipped wind**; + cold + snowing → **Blowing snow**.
- `Clear` in a hot desert at midday can carry a **heat shimmer** overlay (pure presentation).

Why 9 and not 3 or 25: Skyrim/RDR2 show richness comes from variants (drizzle, shower, mist, haze),
but every extra state multiplies authoring and transition tuning. Nine covers the palette needs of
all nine biomes plus coast, while staying small enough to tune and test. If code simplicity matters,
collapse `Drizzle`+`Rain` into `Precip` with an `intensity: f32`; the tables below still work.

Weather archetype → display resolution is the key trick: **the synoptic state never needs to know the
biome**. That is what lets a shared storm travel across borders and change costume.

---

## 4. Transitions, dwell time and anti-whiplash

### 4.1 Dwell times (one "era" = 300 s = 1 game day)

Draw each spell's length at spell start, uniform integer in `[min, max]` eras (optionally bias with
`u^1.5` toward the short end; start with uniform for predictability). Values chosen so the mean spell
is ≈ 12 min and rain never ends before it has been established:

| State | Dwell (eras) | Real time | Notes |
|---|---|---|---|
| Clear | 2–5 | 10–25 min | Long baseline; may repeat itself |
| Fair | 1–4 | 5–20 min | May repeat itself |
| Overcast | 1–3 | 5–15 min | Preferred gate before/after precipitation |
| Mist | 1–2 | 5–10 min | Strongly dawn-weighted; see fog overlay |
| Drizzle | 1–2 | 5–10 min | Mostly an arrival/departure state for Rain |
| Rain | 1–3 | 5–15 min | The comfortable core of a rainy spell |
| Storm | 1–2 | 5–10 min | Mean 1.5; rare; cooldown in §4.2 |
| Snow | 1–3 | 5–15 min | In snow biomes this is the main precip state |
| Wind | 1–2 | 5–10 min | Leaf/dust weather; no precip by itself |

Rationale vs. precedents: BotW's 4 in-game hours on a 24-min day ≈ 17 % of a day; our era is 20 % of
the 5-min day. Valheim re-rolls ≈ every 11 min; Minecraft's rain lasts 10–20 min. Because our day is
only 5 min, tying weather dwell to real minutes (not days) keeps spells 1–5 game days long, which is
the right "cozy" scale.

The model check in §6.3 (ladder rows + palette + this dwell table) yields an overall mean spell of
11–13 min and time shares in the target ranges.

### 4.2 Next-state selection: ladder rows + climate prior

At the end of a spell, compute weights for the 9 candidate states and sample one hash draw:

```
w(s) = Row(prev, s) · gate(s) + λ · 100 · P_loc(s)        (λ = 0.5)
```

- `Row` = base successor tastes (below), in % units, summing to 100.
- `P_loc(s)` = local climate-blended palette from §6 (fraction 0–1), so the second term is in the
  same 0–100 units.
- `gate(s) = clamp(P_loc(s) / 0.05, 0, 1)`: suppresses ladder rows that the local climate forbids
  (desert "Rain" gets Row·0.2, so rain stays possible but rare; Storm in alpine goes to 0).
- Then apply hard rules and modifiers (below), renormalize, sample with one `hash01`.

Base `Row` (percent per next state; blank = 0). This encodes "weather moves one step at a time",
with side doors to Mist and Wind:

| prev ↓ / next → | Clear | Fair | Overcast | Mist | Drizzle | Rain | Storm | Snow | Wind |
|---|---|---|---|---|---|---|---|---|---|
| Clear | — | 55 | 15 | 10 | — | — | — | — | 20 |
| Fair | 30 | — | 30 | 10 | 15 | — | — | — | 15 |
| Overcast | 10 | 25 | — | 10 | 25 | 20 | 10 | — | — |
| Mist | 30 | 30 | 25 | — | 15 | — | — | — | — |
| Drizzle | 10 | 20 | 30 | 15 | — | 25 | — | — | — |
| Rain | 10 | 15 | 30 | — | 25 | — | 20 | — | — |
| Storm | — | 15 | 40 | — | 15 | 30 | — | — | — |
| Snow | 15 | 15 | 35 | 10 | 10 | — | — | — | 15 |
| Wind | 25 | 40 | 20 | — | 15 | — | — | — | — |

Notes on the table: `Clear/Fair/Overcast/Mist` self-transitions are deliberately absent from `Row`
but allowed through the palette term (so a long Clear spell can continue; a non-repeatable state
gets its self-weight zeroed, below). In the row, Storm only follows Rain (the additive palette term
can still grow a lone Storm out of Fair/Overcast in a stormy climate); keep a 6-spell cooldown
between storms. Snow branches toward Overcast/Clear/Wind and can drizzle/sleet out. In practice the
additive palette term dominates long-run frequencies while `Row` keeps sequences plausible.

Hard rules and modifiers, applied in this order after the `w(s)` pass:

1. **Self-repeat:** `w(prev) = 0` unless `prev ∈ {Clear, Fair}` (optionally allow Overcast to extend
   once, and Snow/Wind to extend). Dwell already provides the hold; this stops "Rain, Rain".
2. **Storm cooldown / budget:** `w(Storm) = 0` if any of the previous 6 spells was Storm; also zero
   outside the convective window (§4.4) unless the state is "Snow squall" (cold front; allow 20 %).
3. **Never direct Storm → Clear/Snow** (already 0 in the row); and **no more than 2 consecutive
   "wet" spells** (Drizzle/Rain/Storm/Snow): if the previous two were wet, zero the wet states — the
   chain must pass through Overcast/Fair/Clear.
4. **Recency (anti-repetition):** multiply any non-Clear/Fair state that appears among the last 4
   spells by 0.6. This is the "no weather déjà vu" rule; tested via the frequency of `A,B,A` triples.
5. **Pity:** if 3 consecutive spells were dry in a wet-biome palette (`P_loc(wet) > 0.25`), multiply
   the wet states (Drizzle/Rain/Storm/Snow) by 1.5; if 3 consecutive spells were wet, multiply
   Clear/Fair by 2.0 and Overcast by 1.2. In dry biomes, after 5 consecutive dry spells multiply
   Drizzle by 1.5 when `P_loc(Drizzle) > 0.01`, so a rare rain stays reachable.
6. **Day/night gates:** `w(Mist) *= 1 + 1.5·dawn_window(t)`; `w(Storm) *= storm_diurnal(t)`;
   `w(any precipitation onset) *= 0.6` in deep night (21:00–05:00) except Snow (snow at night is lovely).
7. **Hard gates and fallbacks:** the `gate` term already suppresses states the climate forbids. At
   resolution time, if `Snow` was selected while local T > 3 °C, remap it to `Rain` (a warm-spell
   slip); `Drizzle/Rain` at T < 0.8 °C resolves to snow anyway. For deserts, additionally multiply
   Drizzle/Rain/Storm by 0.4 after the palette pass to make rain a memorable surprise.

**Anti-whiplash summary (testable invariants):**

- No Storm in the 6 spells following a Storm (≥ 30 min of non-storm weather, since every spell ≥ 1 era).
- Every segment between two precipitation spells contains ≥ 1 dry (Clear/Fair/Overcast/Mist) spell.
- No more than 2 consecutive wet spells; wet states average ≤ 20 % of time over any rolling hour in temperate biomes.
- Every state spell length within its `[min, max]` eras.
- **Clear-sky recovery:** after precipitation ends, the next state must be Overcast, Mist, Fair or
  Wind (never a new precipitation state immediately), and `cloud_cover` may not fall below 0.35 for
  at least 60 s so the sun "comes back" over a minute or two.

### 4.3 Ramps: parameters lead/lag, state label lags the blend

Use `smoothstep` (or exponential approach) over durations below. State change at a slot boundary
starts the parameter blend; UI/audio label flips at ≥ 50 % progress. Per-parameter time constants:

| Parameter | τ in | τ out | Max rate | Lead/lag rule |
|---|---|---|---|---|
| `cloud_cover` | 25 s | 25 s | 0.025/s | Leads precipitation: precip target holds off until cloud target ≥ 0.65 **and** cloud has been rising for ≥ 30–60 s (or current cloud ≥ 0.60) |
| `precip_intensity` | 10 s | 16 s | 0.05/s in, 0.03/s out | Lags cloud by 30–60 s; first 20 % ramps in as drizzle |
| `precip_kind` | — | — | — | Switch only while intensity < 0.10 (rain↔snow never snaps mid-storm) |
| `wind_strength` | 5 s | 5 s | 0.06/s | Begins rising with cloud target; gust front adds on top |
| `gust` | 1.2 s | 1.2 s | 0.25/s | No lead; driven by octave noise (§5.2) |
| `wind_dir` | — | — | 2°/s | Slow turn per era, follows prevailing wind |
| `fog` | 20 s | 25 s | 0.03/s | Rises after rain ends or at dawn; clears slower in low sun |
| `thunder_energy` | 8 s | 8 s | 0.08/s | Starts only after precip ≥ 0.4 |
| `humidity` | 120 s | 120 s | 0.002/s | Slow memory; rises at night and with rain |
| `temp_c` | 300 s | 300 s | 0.01 °C/s | Slow; weather offsets applied after diurnal curve |
| `wetness` | 8 s (soak, exponential) | linear, ≈3–5 min to full dry | +0.125/s·(1−W) max; −1/240 s | Ledger; starts ~2 s after rain hits intensity 0.2 |
| `snow_cover` | — | — | +0.006/s at I=1; melt 0.003/s at T>2 °C | Ledger; full cover in ≈3 min of heavy snow, melts in 5–6 min |

State-level blend durations (recommended chart):

| Transition | Duration | Why |
|---|---|---|
| Clear ↔ Fair | 30 s | mood shift, no hazard |
| Fair → Overcast | 45 s | clouds must visibly gather |
| Overcast → Drizzle | 30 s | first drops appear before intensity rises |
| Drizzle → Rain | 25 s | natural intensification |
| Rain → Storm | 20 s | fast but still telegraphed by wind/thunder |
| Anything → Clear | via Overcast, 90–150 s total | "clear-sky recovery"; sun must return gradually |
| Clear/Fair → Mist | 40 s | fog condenses slowly, more so at dawn |

**Front arrival/departure timeline** (phase 2; core arrival = T; radius 500–1100 px, advection ≈18 px/s,
so the edge band from R to 0.55R sweeps the player in ≈12–33 s):

- **T − 60…− 30 s (approach):** the outer cloud halo (≈1.6R) raises `cloud_cover` toward Overcast; wind
  target rises ~0.2; the leading-edge gust (transient +0.3–0.6 for 20–40 s) reaches the player first.
  This is the telegraph: darker sky, moving foliage, clouds in the sky gain speed.
- **T − 15…0 s (first drops):** cloud current ≥ 0.6; the precipitation gate opens; the first 20 % of
  the intensity ramp is drizzle/flurries so rain never arrives as a wall.
- **T 0…+20 s (core):** intensity reaches the front peak; thunder starts only if the convective gate
  passes; wind holds at the front's strength.
- **After the core (falloff < 0.5):** the trailing edge drops back to Overcast/Drizzle, then the
  clear-sky recovery applies (cloud decays over 60–120 s, sun returns only below cloud 0.35, wetness
  lingers 2–5 min, fog may form if it is dawn or dusk).

No `smoothstep` on wetness/snow: linear rates give predictable, testable accumulation. The label
should never be the only driver of parameters: even inside `Rain`, intensity can oscillate 0.45–0.8
with a slow noise octave (period 40–90 s) so rain breathes instead of holding one value.

### 4.4 Day/night coupling (all keyed to `SkyState.time_of_day`)

Since the day is 5 min, express windows as time-of-day; 1 in-game hour = 12.5 s. Use
`SkyState.day_factor()/night_factor()/twilight_factor()` where convenient.

| Window (time_of_day) | In-game time | Effect |
|---|---|---|
| 0.17–0.36 (peak 0.22–0.27) | ≈04:00–08:40 (peak 05:15–06:30) | **Dawn fog/radiation mist bonus:** `fog_target += 0.45 · humidity · (1 − 0.6·wind) · window`; **dew:** wetness floor = `0.25 · humidity` if no precip and wind < 0.4; wind × 0.85 |
| 0.36–0.46 | 08:40–11:00 | Fog burns off; cloud thins; temperature rising |
| 0.46–0.80 (bell 0.66, σ 0.07) | 11:00–19:10 (peak ≈15:50) | **Convective window:** Storm weight × `(0.5 + 1.6·bell(t))`; thunder gate needs it; wind +15 %; humidity −0.10 |
| 0.80–0.88 | 19:10–21:00 | Sunset; onset weights drop; Mist weight rises; wind −10 % |
| 0.88–1.00 + 0.00–0.17 | 21:00–04:00 | **Night:** new precipitation onset weight × 0.6 (snow exempt); temperature −; fireflies visible; clear nights rewarded |

where `bell(t) = exp(−½·((t − 0.66)/0.07)²)` and
`dawn_window(t) = smoothstep(0.17, 0.22, t) · (1 − smoothstep(0.30, 0.36, t))`.

Continuous diurnal curves:

- **Temperature:** `T(t) = T_base + 3.5·cos(2π(t − 0.625))` (peak 15:00, trough 03:00–05:00; ±3.5 °C;
  use ±4.5 in desert/savanna, ±2.5 on coast). Then weather offsets: Rain −2.0 °C, Storm −2.5,
  Snow −1.5, Mist −1.0, Clear day +1.0, Clear night −2.5, Overcast −0.5 (apply slowly, after the
  diurnal curve). Elevation: −9 °C × `smoothstep(0.45, 0.75, elev)`.
- **Humidity:** `H = m + 0.20·night_factor − 0.10·(clear & day) + 0.15·precip + 0.10·fog`, clamped
  0.10–0.95; τ 120 s. Rain only reaches the ground when `H > 0.35` (or accept it as "virga" in dry
  heat: dark clouds, no wetness).
- **Snow / sleet / rain resolution:** T < 0.8 °C → snow; 0.8–2.5 °C → sleet/very wet snow; > 2.5 °C
  → rain (smooth cross-mix of 1–2 minutes when T crosses).
- **Thunder gate:** `convective = bell(t) · smoothstep(8, 16, T) · smoothstep(0.40, 0.70, H)`;
  thunder only when `convective > 0.30`, so storms don't thunder at night, in winter, or in deserts.
  (Dry desert storm = Fire-weather state with `thunder_energy` but `precip` forced to 0: dramatic
  clouds, no wet ground — an authored treat.)
- **Wind diurnal:** ×1.15 in 10:00–18:00, ×0.85 before 08:00.

**Dew and frost:** at dawn, if `Clear/Fair`, add `wetness = max(wetness, 0.25·H)` and (if
`T < 2 °C`) a `frost` visual flag. This makes early mornings read as fresh even after a dry night,
and provides the "clear nights get dew" cozy beat.

---

## 5. Parameters worth simulating

### 5.1 Parameter table

All of these live inside one `WeatherParams` struct (target) + `current` struct + ledgers. Units are
normalized unless noted.

| Parameter | Range | Driven by | What it feeds |
|---|---|---|---|
| `cloud_cover` | 0–1 | state target (§5.3) + noise breathing ±0.03 | `SkyState.cloud_coverage` (currently 0.53), sky pass, cloud shadow, water sky reflection; day darkening factor |
| `precip_kind` | None/Rain/Snow/Sleet | state + local T, switches only at I<0.1 | particle type, splash style, wetness vs snow cover, audio |
| `precip_intensity` | 0–1 | state target × front falloff × noise | particle density, ripple intensity, wetness rate, audio, visibility |
| `wind_dir` | unit vec2 | prevailing wind (from region noise) + slow per-era drift | `SkyState.cloud_wind` direction, front advection, cloud shadow drift, foliage direction |
| `wind_speed_mul` / `wind_strength` | 0.2–1.5 | state target (§5.3) | `SkyState.cloud_wind` magnitude (base 7.4 px/s × mul), `TerrainFxConfig.wind_strength`, cloud speed |
| `gust` | 0–1 | 4-octave noise × state wind + squall boost | foliage `wind_gust` uniform (replaces `0.65+0.35 sin`), leaf/dust particles, audio |
| `fog` | 0–1 | state target + dawn bonus + water_table | fog pass/visibility, firefly dimming, audio muffling |
| `humidity` | 0–1 | `m` + night/precip memory | precip reaching ground, dew, fog bonus, drying rate |
| `temp_c` | −15…40 °C | climate t + elevation + diurnal + weather offsets | snow/sleet/rain resolution, wet↔frozen, optional gameplay (cold) |
| `thunder_energy` | 0–1 | Storm × convective gate | lightning cadence, screen flash (accessibility option), rumble |
| `visibility` | 0–1 | derived: `1 − 0.65·fog − 0.35·precip − 0.15·snow_cover − 0.15·night` (clamped 0.15–1) | distant fade / draw distance (optional), gameplay (optional) |
| `ripple` | 0–1 | derived: `precip_intensity · (0.4 + 0.6·wind)` | water ripple/splash uniforms |
| `puddle` | 0–1 | derived: `smoothstep(0.55, 0.8, wetness)` | puddle sheen overlay (v3) |
| **Ledger** `wetness` | 0–1 | soak/dry ODE (§5.4) | ground/foliage darkening, puddles, fireflies hiding, audio splashes |
| **Ledger** `snow_cover` | 0–1 | accumulation/melt ODE | snow tint overlay, prop snow (v3) |
| **Ledger** `temp_memory`, `humidity_memory` | °C, 0–1 | τ 300 s / 120 s | avoids parameter snaps across state changes |

### 5.2 Wind: octaves + squall

Use Valheim's four-octave recipe (it is cheap and reads wonderfully on foliage and clouds):
`wind = Σ_{k=0..3}` of a signed hash/value noise at periods `16/8/4/2 s` (or 10/5/2.5/1.25 s as in
Valheim), weights `1, 0.5, 0.25, 0.125`, each octave offsetting direction by up to `2π/2^k` and
intensity by `±0.5/2^k`. Normalize to 0–1, multiply by the state's `wind_strength` target, then:
- output `wind_strength` for `TerrainFxConfig` (so foliage sway) and `cloud_wind = dir · base_speed · mul`;
- output a separate `gust` (fast octaves + 0.3–0.6 transient at a front's leading edge for 20–40 s);
- keep the existing shader wave (period ≈ 2.2 s) — it already gives the fine motion; the new octaves
  replace only the hard-coded `0.65 + 0.35·sin(0.45 t)` envelope.

Front advection should share the same wind direction, at `× 2.5` speed (≈18 px/s initially). That
single coupling ("clouds, leaves and storms all blow the same way") is what makes weather feel
physical. Prevailing direction can be a slow 2D noise field (period ≈ 1024 px) rotating the base
`(7.0, 2.5)` by up to ±35°, plus a per-era drift of ≤15°.

### 5.3 State target table (the parameter presets)

| State | cloud | precip I | fog | wind | Notes |
|---|---|---|---|---|---|
| Clear | 0.12–0.20 (t 0.16) | 0 | 0 | 0.20–0.35 | Dawn fog bonus still applies |
| Fair | 0.30–0.42 (t 0.36) | 0 | 0.02 | 0.30–0.40 | Wispy cumulus, bright |
| Overcast | 0.72–0.86 (t 0.80) | 0 | 0.06 | 0.40–0.50 | Dim but dry |
| Mist | 0.20–0.55 | 0–0.10 | 0.45–0.70 | 0.15–0.30 | Wind > 0.7 should dissipate toward Fair/Overcast |
| Drizzle | 0.86–0.90 | 0.20–0.35 | 0.12 | 0.45–0.55 | Long, gentle; great for ambiance |
| Rain | 0.92–0.96 | 0.45–0.80 | 0.15 | 0.60–0.80 | intensity breathes ±0.15 |
| Storm | 0.97–1.0 | 0.85–1.0 | 0.20 | 1.0–1.3 | thunder only via gate; gusty |
| Snow | 0.88–0.94 | 0.35–0.80 | 0.20 | 0.45–0.65 | Blizzard label if I≥0.65, wind≥1.0 |
| Wind | 0.25–0.40 | 0 | 0.02 | 1.0–1.4 | No precip; hot+dry → dust, cold+snow → blowing snow |

Lightning (cozy): while `thunder_energy > 0.5`, Poisson hazard `λ = 0.03 + 0.10·thunder_energy` per
second (≈ one flash every 8–30 s), of which only ~25 % spawn a visible bolt within 200–900 px of the
player; the rest are sheet flashes + delayed rumble (0.3–2.0 s by distance). **No damage, no fire.**
Provide an accessibility toggle that reduces flashes to a soft glow. (Minecraft's 1/100000 per
loaded chunk-tick lightning is far noisier; RimWorld's bolts ignite fires — neither suits a cozy game.)

### 5.4 Wetness, puddles, snow (the "aftermath" layer)

The cheapest big payoff. Measured precedent: Valheim blends a global `_Wet` shader value over 15 s
and terrain stays wet visually until it dries ([EnvMan](https://raw.githubusercontent.com/Vapok/BetterSleepBruh/main/EnvMan.cs));
RDR2 persists mud/footprints/wet ground; RimWorld accumulates snow depth on a grid and melts it.
Recommendation for us:

```
dW/dt = +precip_reaching_ground · (1 − W) / 8 s                    // exponential soak
       − (1 − precip) · (0.4 + 0.4·sun_factor + 0.3·wind) / 240 s  // linear dry, clamped ≥ 0
```

- Soak: heavy rain wets grass in ≈10 s, drizzle takes ≈1–1.5 min (drizzle scales the rate by its intensity).
- Dry: ≈4 min in full sun with breeze (bracket ≈1.0), ≈8–9 min in overcast calm; never while raining.
- `puddle = smoothstep(0.55, 0.80, W) · (0.5 + 0.5·max(precip last 5 min))`; puddles decorative.
- Snow: `snow_cover += 0.006 · intensity · dt` where T < 1 °C and snow is falling (≈3 min to full
  cover); melt at `0.003/s` when T > 2 °C, plus `0.002/s` in direct sun; rain on snow accelerates
  melt ×2. **Apply a snow-tint overlay only where the local climate/coldness supports it**
  (`snow_cover × coldness(local T, elevation)`) so it doesn't paint snow on the desert next door.
  In an infinite world either keep a small ring of 64 px cells around the camera as the ledger or
  simply treat the global scalar as "how much snow fell recently" and multiply by local coldness —
  the latter is save-tiny and border-safe; choose per-camera ring only if footprints/snowmen matter.
- Puddles/wetness use the same local multiplier idea for drying (desert dries ~2× as fast).

### 5.5 Slow "season-less" variation

There are no seasons; avoid stale weather by adding one low-frequency "synoptic mood" noise with a
period of **4–8 game days (20–40 min)**, sampled from the hash of `day / 6`: a bias `b ∈ [−0.12,
+0.12]` added to the moisture term used for palette roll (`P_loc(precip) *= 1 + 2b`) and to
temperature (`+2b` °C). This gives wet weeks and dry weeks, which is exactly what seasons would
provide, without a seasonal data model. It is stateless if sampled from day hash; keep a rolling
value in the ledger if you want it to change only at spell boundaries.

---

## 6. Per-biome weather palettes

### 6.1 How to derive them from the existing climate fields

The terrain already computes everything needed:

```
w_b(p) = biome_weights_coupled(t, m, e, steep, water_table)[b]      // smooth, sums to 1
P_loc(p)[s] = Σ_b w_b(p) · P_b[s]                                     // palette = weighted rows
```

- `P_b[s]` = the anchor roll weights in §6.2 (per 100).
- Because `w_b` is the *same* smooth function the painter uses (CLIMATE_BAND 0.028,
  WHITTAKER_SIGMA 0.045, measured blend bands 144–224 px), the weather palette changes over the
  same 100–250 px hand-over. No "biome boundary" code in weather at all.
- For local temperature resolution, use a piecewise-linear map of `t` (anchored at 0.30 → 2 °C,
  0.50 → 15 °C, 0.80 → 32 °C), then subtract elevation (`−9 °C · smoothstep(0.45, 0.75, elev)`), add
  diurnal and weather offsets. This reproduces the anchor temperatures below.
- **Coast/beach** (not a biome in the repo): derive `coast(p) = 1 − smoothstep(0, 320 px,
  distance_to_water)` from the hydro/water table; mix the Coast palette in with weight
  `0.7·coast`. Sea fog uses the same Mist expansion with a dawn bias; wind gets +20 %.
- **Open water (ocean/lake)** uses the Coast palette with Mist +20 %, Storm +1–2 points, wind ×1.15
  (renormalize) — an illustrative tweak, not simulated.
- Optional spatial smoothing: evaluate `w_b` as the average of 5 taps (centre + ±128 px) so the
  palette doesn't chase the player's pixel position; this is cheap (5 `biome_weights_coupled` calls
  per 0.1 s) and removes 1-frame turns at border ziggurats.
- **Never pick a hard biome label for weather**, and never re-roll the synoptic state because the
  biome changed. Borders change only *how the current weather resolves*.

### 6.2 Anchor palettes (roll weights per 100; resolved-look columns)

Anchor temperature/humidity/wind/fog multipliers describe the biome centre. The nine weights are the
*spell-start roll weights* (not time shares; long-dwell states get more time than their roll weight —
see §6.3). In cold rows the "Drizzle/Rain" columns will resolve as sleet/snow at runtime.

| Biome (climate anchor) | T °C | Hum | wind× | fog× | Clear | Fair | Overcast | Mist | Drizzle | Rain | Storm | Snow | Wind |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Emerald Meadow (t .48, m .55) | 15 | .55 | 1.00 | 1.0 | 28 | 27 | 16 | 5 | 9 | 9 | 3 | 1 | 2 |
| Autumn Woodland (t .48, m .30) | 13 | .48 | 1.15 | 1.3 | 30 | 24 | 18 | 9 | 7 | 6 | 2 | 1 | 3 |
| Boreal Taiga (t .30, m .50) | 2 | .62 | 1.05 | 1.0 | 22 | 18 | 20 | 6 | 6 | 6 | 1 | 15 | 6 |
| Snowy Alpine (t .28, high e) | −7 | .60 | 1.50 | 1.2 | 25 | 14 | 18 | 5 | 0 | 2 | 0 | 24 | 12 |
| Gloamfen Marsh (t .50, m .80, wet) | 14 | .82 | 0.65 | 2.0 | 14 | 16 | 24 | 21 | 13 | 7 | 2 | 1 | 2 |
| Sunlit Savanna (t .72, m .50) | 27 | .42 | 1.20 | 0.5 | 42 | 24 | 12 | 1 | 5 | 8 | 4 | 0 | 4 |
| Sunbaked Desert (t .82, m .20) | 33 | .22 | 1.30 | 0.3 | 62 | 20 | 5 | 0 | 1 | 1 | 1 | 0 | 10 |
| Rainforest (t .78, m .82) | 28 | .88 | 0.85 | 1.1 | 12 | 18 | 20 | 6 | 13 | 20 | 9 | 0 | 2 |
| Highland Rock (t .42, e .7–.9) | 5 | .55 | 1.60 | 1.3 | 26 | 18 | 18 | 10 | 3 | 8 | 3 | 10 | 4 |
| Coast / Beach (derived, t .48, m .65) | 15 | .72 | 1.40 | 1.6 | 22 | 21 | 15 | 14 | 10 | 8 | 5 | 0 | 5 |

Reading the rows:

- **Cozy core (Meadow, Autumn):** mostly Clear/Fair, a fifth Overcast, ~15 % precipitation rolls;
  autumn gets more mist and wind.
- **Gloamfen Marsh:** highest mist (21) and drizzle (13); wind damped (0.65×) so fog lingers;
  Storm still only 2. Its identity is "soft grey wet", not tropical.
- **Boreal Taiga:** Snow 15 is the explicit frozen state; the 12 points of Drizzle/Rain resolve to
  sleet/snow at 2 °C, so effective frozen precip ≈ 16 % of time. Wind 6 (blowing snow).
- **Snowy Alpine:** Snow 24 + Wind 12; no Storm; Rain 2 exists only to become sleet in a warm spell.
  This is the "weather is the environment" biome; wind chill matters cosmetically.
- **Sunbaked Desert:** 62 Clear, 10 Wind (dust), 1 each of precip; the Rain 1 will often be virga
  (H < 0.35 ∩ T 33 °C) → make it a rare, memorable dark-cloud-and-rain event that visibly wets the
  sand for 2 minutes.
- **Rainforest:** only 12 Clear, 20 Rain + 9 Storm; humidity 0.88 keeps mist and drizzle common;
  precip intensity gets ×1.25 (short heavy bursts) via the biome-local modifier.
- **Highland Rock:** wind 1.6× and fog 1.3×; Mist 10; Snow 10 even at moderate elevation, matching
  the terrain's snow overlay; rock has the worst flying weather in the game.
- **Coast:** Mist 14 (sea fog) with fog ×1.6; wind 1.4×; Storm 5 (squalls come from the sea).

Local modifiers applied after palette mixing (multiplicative, gently bounded):

| Modifier | Rule |
|---|---|
| Temperature | piecewise t → °C; −9 °C · smoothstep(0.45, 0.75, elev); diurnal ±3.5; state offsets |
| Precip intensity | × `(0.8 + 0.4·m)`; Rainforest/Coast ×1.25; Desert ×0.5 (often 0 → virga) |
| Wind multiplier | biome `wind×` from table; coast +0.2; high wind also raises storm gust amplitude |
| Fog multiplier | biome `fog×`; × `(1 + 1.2·water_table)`; × `(1 + 1.0·dawn_window)` |
| Snow | resolved from T; explicit `Snow` row weight gates it; taiga/alpine `Wind`+snow = blowing snow |
| Storm | `gate` from palette; × convective diurnal; × biome dry factor (desert 0.4) |
| Coast blend | mix Coast palette with weight `0.7·coast(p)`; sea fog +20 % at dawn |

### 6.3 What the numbers produce (model check)

The following is the result of a 100k-era Monte-Carlo run of the base §4.2 formula (`Row` + palette
with λ = 0.5 + `gate`, self-repeat ban, recency ×0.6, 6-spell storm cooldown, the §4.1 uniform
dwell) *before* the extra pity/day-night/desert rules. It confirms the palettes land in the intended
cozy ranges:

| Biome | Clear+Fair | Overcast | Mist | Drizzle+Rain+Snow | Storm | Wind |
|---|---|---|---|---|---|---|
| Emerald Meadow | 64.2 % | 14.3 % | 4.9 % | 13.1 % | 1.4 % | 2.1 % |
| Autumn Woodland | 64.3 % | 14.4 % | 5.5 % | 11.9 % | 1.0 % | 3.0 % |
| Boreal Taiga | 58.5 % | 15.0 % | 4.8 % | 16.4 % | 0.5 % | 4.8 % |
| Snowy Alpine | 65.4 % | 14.4 % | 4.7 % | 8.7 % | 0.0 % | 6.8 % |
| Gloamfen Marsh | 57.0 % | 16.6 % | 8.0 % | 15.2 % | 1.1 % | 2.1 % |
| Sunlit Savanna | 68.8 % | 13.0 % | 1.0 % | 11.4 % | 1.6 % | 4.2 % |
| Sunbaked Desert | 80.6 % | 10.5 % | 0.0 % | 2.1 % | 0.4 % | 6.5 % |
| Rainforest | 54.4 % | 16.5 % | 5.1 % | 18.9 % | 3.2 % | 1.9 % |
| Highland Rock | 61.6 % | 14.5 % | 5.6 % | 12.8 % | 1.4 % | 4.0 % |
| Coast | 59.4 % | 14.3 % | 6.1 % | 13.6 % | 2.1 % | 4.5 % |

Notes:

- Mean spell length across biomes is 11–13 min (the dwell table is doing the work); "Clear+Fair"
  occupying 54–81 % of time is the cozy target.
- In Taiga and Alpine, nearly all "Drizzle/Rain" resolves to sleet/snow, so effective frozen
  precipitation is ≈16 % (Taiga) and ≈9 % (Alpine) of time.
- **Storm cadence:** with a 1–2 era Storm duration (mean 7.5 min), 1 % of storm time ≈ 0.08 storm
  spells per hour (one every ~12 h); the Rainforest's 3.2 % ≈ 0.26/h (one every ~4 h). These are
  "events", not regular features. For a livelier showcase, multiply the Storm roll weight ×3
  in wet biomes (Meadow 3→10, Rainforest 9→27, Coast 5→15, Savanna 4→12): the formula above then
  lands at ~4–9 % storm time, i.e. one storm roughly every 1.5–3 h depending on biome. Also keep the cooldown so
  they never chain.
- These shares move ±1–2 points if you collapse Drizzle+Rain into a single Precip state or make
  dwell non-uniform; treat the table as target budgets for tuning, and re-run the check after any
  change (make it an automated test, §7.4).

### 6.4 Crossing a border (the walk test)

Player walking at 68 px/s crosses a 150 px blend band in ≈2.2 s and a 250 px band in ≈3.7 s. That is
faster than any sensible weather transition, so:

1. The synoptic spell (state, intensity) **does not depend on the player's biome** — it continues.
2. Only the resolved look changes: e.g., Rain in Meadow → Snow in Snowy Alpine; Drizzle in Desert
   edge → virga/exhausted; Mist in Marsh → thin haze in Savanna. This passes through the same
   palette-mixed `P_loc` and temperature map, so it changes continuously.
3. Apply τ_climate = 10 s (a first-order filter) to the local-resolution targets (precip kind mix,
   intensity multiplier, fog multiplier, wind multiplier) before feeding the per-parameter τs. A
   68 px/s walk therefore resolves biome differences over ≈10–20 s / 700–1400 px of travel, which
   feels like "the rain is turning to snow as I climb" rather than a switch.
4. Keep the *state label* for UI/audio tied to the synoptic state (e.g., "Rain") and show the local
   resolution ("Snow" in alpine) as a sub-label, so the player can see the system is the same one.

This is BotW's `ClimateTransitionProgress` idea in simpler form, and Valheim's "one global roll,
biome maps it" idea extended with local temperature.

---

## 7. Determinism, seeds and forecast

### 7.1 Fixed-step clock and tick units

- Run the weather core in a fixed 0.1 s step (10 Hz) in Bevy's `FixedUpdate` (or a manual
  accumulator with max catch-up of e.g. 8 steps per frame). Render interpolation is fine; state
  transitions happen only on ticks. All durations are integer ticks: `era = 3000 ticks`,
  dwells 3000–15000 ticks, ramps 200–600 ticks. (`FixedUpdate` docs:
  [docs.rs](https://docs.rs/bevy/latest/bevy/app/struct.FixedUpdate.html); fixed-step rationale:
  [Gaffer On Games – Fix Your Timestep!](https://gafferongames.com/post/fix_your_timestep/).)
- Weather time should be independent of `SkyState.auto_cycle`: keep `time_of_day` driven by sky,
  weather by its own tick counter. If the debug `P` pauses the day, the weather still evolves (or
  pause both deliberately — but then pause the weather clock too, not just the sun).
- The 10 Hz rate is plenty: fastest user-visible parameter is `gust` (visually smooth via render
  interpolation of the 1.2 s τ); front positions move < 2.5 px per tick.
- Pause/sleep: if a rest system is added later, advance the clock by the elapsed rest duration in
  one deterministic jump (or quantize to eras), don't simulate 10k ticks.

### 7.2 Hash-based synthesis (no global RNG)

Derive everything stateless from `(seed, era, [cell], draw)` so weather is replayable, forecastable
and independent of frame/entity order:

```
era          = tick / 3000
h            = splitmix64(seed ^ STREAM ^ era*PHI ^ cx*P1 ^ cy*P2 ^ draw*P3)   // any good mixer
u            = (h >> 11) * 2^-53                                              // 0..1
```

- Use the repo's existing `SplitMix64`/hashing helpers (already used for fireflies and seeds).
  SplitMix/`splitmix64` is a splittable, well-tested family ([Steele, Lea & Flood, OOPSLA 2014](https://gee.cs.oswego.edu/dl/papers/oopsla14.pdf));
  for independent streams per `(era, cell)` a counter-based RNG (Philox) is the canonical reference
  ([Salmon et al., SC 2011](https://thesalmons.org/john/random123/papers/random123sc11.pdf));
  PCG is a good alternative if you want a stream object ([O'Neill 2014](https://www.cs.hmc.edu/tr/hmc-cs-2014-0905.pdf)).
- **Streams:** `STREAM_SYNOPTIC` (era state/dwell), `STREAM_FRONTS` (per front cell), `STREAM_GUST`
  (noise octaves, sampled by time index), `STREAM_LIGHTNING`, `STREAM_VFX` (visual-only, may use
  frame time and pos). Never draw world-state decisions from a sequential RNG shared with VFX.
- **Dwell without stateful memory:** stateful simulation is fine, but a stateless option makes
  infinite-world forecasts trivial: at each era, hash `start(era) < p_start`; a start draws
  `{state, length}` from the palette/row and covers eras `[start, start+length)`. To find the state
  at any era, walk back up to `max_len = 5` eras and take the most recent start that still covers
  the era; if none, that era itself is a start. Anti-repeat/Markov rows can look up the previous
  start the same way (bounded walk). O(5)–O(25) hashes per query, no stored spell list.
- **Fronts (phase 2):** front cells on a 2048 px lattice in advected space
  `q = p − D(t)`; `D` accumulates `wind_dir · base_speed · 2.5 · dt` in fixed-point (i32 1/256 px)
  each tick. A cell+era hashes: `present` (p ≈ 0.18), `kind` (from synoptic state), `radius`
  500–1100 px, `peak` 0.4–1.0, `offset` within the cell. The player samples the 3×3 cells around
  `q_player`; each front contributes `peak · smoothstep(R, 0.55R, dist)`, and overlapping fronts
  combine by max (or max + 0.35·sum of the rest). The same `q` is used for prevailing-wind noise.
  Because `q` drifts with wind, fronts visibly move, arrive over ~15–30 s and leave; nothing is
  spawned relative to the player.
- **Prevailing wind:** direction = base `(7.0, 2.5)` rotated by ±35° from a 1024 px value-noise
  field at `q`; per-era drift ±15° hashed. Speed 0.5–2.0× base; weather fronts share the direction.
- **Forecast:** evaluate the same pure functions at the player's current `q` for the next 2–3 eras
  (10–15 min ahead) — free, exact, no uncertainty needed for a cozy game. Optionally show a 3-icon
  strip ("now / next / after") like BotW, or "tomorrow" like Stardew (our "tomorrow" = next era).
  If fronts are added, forecast can evaluate `q + D(Δ)`, i.e. where the player's air column will be.
- **Float determinism:** make all decisions (state, dwell, presence, variant) from integer hashes;
  use `f32` only for continuous targets. Avoid `sin/cos` in decisions (libm differs across
  platforms); for wind directions use a small precomputed direction table or accept cosmetic
  last-bit drift. Iterate fixed-size arrays, never `HashMap` order, in simulation code.

### 7.3 Save-friendly single state

Recommended shape (explicit fields, quantize floats to 1e-3 when serializing; ~100–160 bytes with
MessagePack/postcard, or ~1–2 KB as JSON for debugging):

```
WeatherSaveV1 {
  version: u16, seed: u64, tick: u64,              // tick is the fixed-step clock
  advection: [i32; 2],                             // fixed-point 1/256 px (fronts)
  regime: u8, next_regime: u8,                     // current + upcoming spell (forecast consistency)
  spell_left: u16,                                 // ticks remaining in current spell
  intensity: f32,                                  // 0..1 synoptic strength
  current: WeatherParams, target: WeatherParams,   // 14 f32 each (incl. current targets)
  transition: { from: u8, to: u8, elapsed: u16, duration: u16 },
  wetness: f32, snow_cover: f32,
  temp_memory: f32, humidity_memory: f32,
  wind_dir: [f32; 2], wind_speed_mul: f32,         // gust itself uses tick-indexed hash; no phase needed
  last_regimes: [u8; 4],                           // recency/anti-repeat
  forced: Option<{ kind: u8, until_tick: u64 }>,   // debug/quest/cozy override
  flags: u32
}
```

Rules: save only the ledger + current spell/transition; recompute palettes, local climate, diurnal
curves and pure targets on load from `(seed, tick, position)`. If you go fully stateless for the
synoptic layer, drop `regime/next_regime/spell_left` and re-derive; keep only the ledger,
transition and advection. Never serialize particles, audio, VFX or per-frame values; clamp all
loaded values; keep `version` and a migration match. (If a sequential RNG is ever used, save its
counter/state too — another reason to prefer hashed streams.) Minecraft's world save shows this
pattern: the weather cycle state is just `{clearTime, rainTime, thunderTime, raining, thundering}`
([port notes](https://raw.githubusercontent.com/tachyne/tachyne-world/85133967041baf77de3ae92f30a8f1b2b57d99f8/internal/server/weather.go)).

### 7.4 Testing plan

Pure functions make almost everything unit-testable; the existing headless Bevy test pattern in
`sky.rs` (manual duration, `app.update()`) is the right harness.

1. **Distribution tests:** with a fixed seed, rolling 100k next-states from each (prev, palette)
   reproduces the palette targets within ±1–2 % for frequencies and stays inside dwell bounds.
   Assert the time-share budgets in §6.3 (Meadow Clear+Fair 55–70 %, desert ≥ 75 %, etc.).
2. **Sequence invariants:** no Storm within cooldown; no AA for non-repeatable states; max 2
   consecutive wet spells; every precipitation spell separated by a dry one; Clear/Fair only repeaters.
3. **Rate tests:** simulate 24 h at 10 Hz with random events; assert per-tick parameter deltas never
   exceed the §4.3 maxima, all ranges stay clamped, and `cloud_cover` leads `precip_intensity`
   (precip > 0.05 implies cloud ≥ 0.6 for ≥ 20 s prior), except debug forced weather.
4. **Determinism/replay:** same `(seed, tick seeds)` → byte-identical `WeatherSaveV1`; two runs with
   different frame rates (10 fps vs 144 fps headless) produce identical tick-indexed state;
   separate runs with the same seed but different `HashMap` insertion order identical (no map order).
5. **Save round-trip:** save at 100 random ticks, reload, run 600 ticks, compare hashes against an
   uninterrupted run. Test unknown/missing version, NaN/out-of-range fields clamped.
6. **Border walk test:** sample along straight world transects across each biome pair at 68 px/s;
   assert the synoptic state only changes at era boundaries, resolved `precip_kind`/intensity blend
   monotonically, and max target step per second stays under limits (no seam pops). Assert the same
   storm continues across the border.
7. **Forecast test:** forecast for `t+Δ` computed at `t` equals the state simulated at `t+Δ` when
   fronts are disabled (and within tolerance with fronts, given the same player q).
8. **Day/night tests:** no new thunder outside the convective window; Mist onset elevated at dawn;
   frost/dew only at dawn; snow resolution at T thresholds; snow cover melts above 2 °C.
9. **Golden trace:** 24 h of `(state, intensity, round(params))` hashed as a snapshot for tuning
   reviews; changes to tuning must update the golden hash deliberately.
10. **Cozy acceptance test:** storm time < 3 % and precipitation < 20 % in Meadow, zero damage-type
    effects exist, and an "accessibility" flag disables lightning flashes and caps storm weight.

---

## 8. Implementation phases (suggested)

- **Phase 1 — core loop (small):** `WeatherCore` resource + 10 Hz fixed step; 9-state ladder with
  `Row`/palette formula, dwell, anti-repeat, storm cooldown, day/night gates; `WeatherParams`
  current/target with per-parameter τ; local palette mixing via `biome_weights_coupled`; temperature
  resolution; wetness ledger; write `SkyState.cloud_coverage` / `cloud_wind`; feed
  `TerrainFxConfig.wind_strength` + new gust to the foliage shader; unit/property tests. No fronts,
  no particles, no audio yet — the sky/cloud shadows/foliage already sell it.
- **Phase 2 — fronts + forecast + storm:** advected front cells; leading-edge gust; forecast strip
  (next 2–3 eras); thunder/lightning timing with audio placeholder; rain/snow particle pools;
  ripple uniform for `water_world`.
- **Phase 3 — aftermath + cozy polish:** wet sheen/puddles, snow tint, dawn fog overlay, fireflies
  suppress, ambient audio, HUD weather icon, accessibility/cozy options, optional coast blending,
  slow synoptic mood noise.

Suggested ownership: simulation core + tests (one implementer), sky/atmosphere parameter hooks
(existing sky pass), VFX/particles + shaders (existing fx/shader lane), audio later.

---

## 9. Risks, pitfalls, open questions

- **300 s day vs cozy pacing.** Our design deliberately keys spells to real minutes and slots to
  the 5-min day. If the team lengthens the day later (BotW-like 24 min), keep `ERA_SECONDS = 300`
  independent of `day_length_secs`; only the diurnal-window curves read `time_of_day`. Decide before
  tuning.
- **Don't let biome labels drive weather.** The single most likely bug is re-rolling weather when
  `biome_at` changes at a border. Use weights + temperature only; test the walk transect.
- **Storm frequency expectation.** Baseline is "rare event". If playtests say "we never see storms",
  raise Storm roll weight (2–4× in wet biomes) or add a one-per-session pity storm in the afternoon
  window; don't shorten cooldown below 3 eras or storms will feel random.
- **No seasons:** the slow synoptic mood noise (§5.5) is doing a lot of work; make sure it's
  included or weather variety will feel flat within a session.
- **Snow accumulation in an infinite world:** global scalar × local coldness is the border-safe
  choice; a per-cell snow grid is heavier and only worth it if footprints/snowmen are planned.
- **Lightning/flash accessibility:** photosensitivity is a real concern; default to no visible bolt
  in "cozy" and offer a flashes-off toggle from day one.
- **Determinism traps:** frame-dt-dependent advection, `f32` trig in decisions, `HashMap` iteration,
  sequential RNG shared with VFX, and `Time` catch-up steps. The hash/stream discipline above
  prevents all of them.
- **Scope creep toward full meteorology.** The literature's pressure/advection approaches are
  tempting ([CESCG 2026](https://cescg.org/cescg_submission/hybrid-weather-simulation-system-for-real-time-rendering));
  for a pixel-art sandbox the state + palette + fronts hybrid captures ~95 % of the feel for ~10 %
  of the complexity.
- **Open questions for design:** (1) keep 300 s day? (2) baseline or livelier storm frequency?
  (3) any gameplay effects of weather (wetness slowing, cold, fishing, forage) or purely cosmetic
  + ambiance? (4) Should the player be able to influence weather (BotW's `Clear Skies` shout /
  Stardew's rain totem / Skyrim weather-clearing) — a nice future cozy magic hook. (5) Is a forecast
  HUD wanted, and does it show "now/next/after" or a clock?

---

## 10. References

**Games & technical breakdowns**

- Minecraft weather tick code, timers, gradients: [Technical Minecraft Wiki – Weather](https://techmcdocs.github.io/pages/GameTick/Weather/)
- Minecraft weather overview & timers: [Minecraft Wiki – Weather](https://minecraft.wiki/w/Weather), [Thunderstorm](https://minecraft.wiki/w/Thunderstorm), [Tick](https://minecraft.wiki/w/Tick), [Biome temperature](https://minecraft.fandom.com/wiki/Biome?oldid=1928584)
- Minecraft weather cycle port (independent rain/thunder timers, 5 s fades): [weather.go](https://raw.githubusercontent.com/tachyne/tachyne-world/85133967041baf77de3ae92f30a8f1b2b57d99f8/internal/server/weather.go)
- Skyrim WTHR record: [UESP Skyrim Mod:Mod File Format/WTHR](https://en.uesp.net/wiki/Skyrim_Mod:Mod_File_Format/WTHR)
- Skyrim CLMT record: [UESP Skyrim Mod:Mod File Format/CLMT](https://en.uesp.net/wiki/Skyrim_Mod:Mod_File_Format/CLMT)
- Trans Delta meaning: [Oblivion Construction Set Wiki – SetWeather](https://cs.uesp.net/wiki/SetWeather)
- Skyrim weather-by-region chance tables: [STEP – Skyrim Weather Reference](https://stepmodifications.org/wiki/SkyrimSE:Weather_Reference)
- BotW world/weather manager: [ZeldaMods – WorldMgr](https://zeldamods.org/wiki/WorldMgr/en), [zeldaret/botw worldManager.cpp](https://github.com/zeldaret/botw/blob/18351561ff0746c9c071b7edf49ea8a9954d6934/src/KingSystem/World/worldManager.cpp)
- BotW weather stats video: [The STATS behind Weather in Breath of the Wild](https://www.youtube.com/watch?v=KVpClHn4hw8); climate/area counts: [BotW Weather & Temperature guide](https://gamertagmythras.com/blog/zelda-breath-of-the-wild/botw-weather-temperature-guide)
- BotW GDC 2017: [Change and Constant](https://www.gdcvault.com/play/1024562/Change-and-Constant-Breaking-Conventions-with-The-Legend-of-Zelda-Breath-of-the-Wild); summary: [Thumbsticks](https://www.thumbsticks.com/gdc-17-breath-of-the-wild-science-lies/)
- RDR2 weather types & transition native: [rdr3_discoveries weather_types.lua](https://raw.githubusercontent.com/femga/rdr3_discoveries/master/weather/weather_types.lua)
- GTA V/RDR2 weather overview (secondary): [Zerocade](https://zerocade.in/guides/how-game-weather-works-gta-6-microclimates-explained); sky analysis: [Digital Foundry](https://digitalfoundry.net/articles/digitalfoundry-2018-red-dead-redemption-2-tech-analysis)
- SIGGRAPH 2019 "Creating the Atmospheric World of Red Dead Redemption 2": [Advances in Real-Time Rendering part 2](https://www.youtube.com/watch?v=9-HTvoBi0Iw), [course](https://advances.realtimerendering.com/s2019)
- RDR2 weather pacing complaint: [Realistic Weather mod](https://nexusmods.com/reddeadredemption2/mods/10004)
- Valheim EnvMan decompiled: [EnvMan.cs](https://raw.githubusercontent.com/Vapok/BetterSleepBruh/main/EnvMan.cs); 666 s measurement: [r/valheim](https://reddit.com/r/valheim/comments/qepzf0/weather_system); tables: [Valheim weather DB](https://valheimdb.com/weather), [Meadows](https://valheim.gaming.tools/biomes/meadows)
- Stardew weather source: [Game1.cs](https://raw.githubusercontent.com/Dannode36/StardewValleyDecompiled/main/Stardew%20Valley/StardewValley/Game1.cs), [LocationWeather.cs](https://raw.githubusercontent.com/Dannode36/StardewValleyDecompiled/main/Stardew%20Valley/StardewValley.Network/LocationWeather.cs); wiki: [Modding:Weather data](https://stardewvalleywiki.com/Modding:Weather_data), [Weather](https://stardewvalleywiki.com/Weather); seasonal odds (secondary): [Assorted Meeples](https://assortedmeeples.com/when-does-it-rain-in-stardew-valley)
- RimWorld weather & commonality: [RimWorld Wiki – Environment](https://rimworldwiki.com/wiki/Environment); decompiled weather manager/decider notes: [RimModNotes chunk-29](https://raw.githubusercontent.com/RunningBugs/rimworld-RimModNotes/main/80-TheSeaExpansion/docs/research/chunk-29.md)
- Death Stranding Timefall: [IGN – check weather](https://ign.com/wikis/death-stranding/How_to_Check_the_Weather), [IGN – Timefall shelters](https://ign.com/wikis/death-stranding/How_to_Stop_Timefall_Rain_and_Snow_-_How_to_Unlock_Timefall_Shelters,_How_do_Timefall_Shelters_Work), [GameSpot – how weather works](https://gamespot.com/articles/death-stranding-timefall-guide-how-weather-works-a/1100-6471005/), [Order 27 / Weather Station](https://deathstranding.fandom.com/wiki/Order_No._27:_Chiralium_Gauge_Delivery:_Weather_Station)
- Sea of Thieves storm: [SoT Wiki – Storm](https://seaofthieves.wiki.gg/wiki/Storm), [Inn-side Story #16: Storms](https://www.youtube.com/watch?v=v7DgXtX2rXk), [GDC 2019 tech art](https://www.youtube.com/watch?v=KxnFr5ugAHs)
- The Long Dark weather: [PC Gamer – weather overhaul](https://www.pcgamer.com/uk/the-long-dark-update-adds-new-region-and-improved-but-no-less-lethal-weather), [The Long Dark Wiki – Weather](https://thelongdark.fandom.com/wiki/Weather), [community timing](https://reddit.com/r/thelongdark/comments/9eqty3/interval_between_blizzards)
- Horizon Forbidden West superstorms: [GDC 2022 session](https://schedule.gdconf.com/session/the-real-time-volumetric-superstorms-of-horizon-forbidden-west/882647), [slides (PDF)](https://media.gdcvault.com/GDC+2022/Speaker+Slides/TheReal-timeVolumetricSuperstormsOfHorizonForbiddenWest_Schneider_Andrew.pdf)

**Methods, weather generation, RNG, determinism**

- Wilks & Wilby, *The weather generation game: a review of stochastic weather models* (1999): [PDF](https://perso.univ-rennes1.fr/valerie.monbet/doc/Wilks&Wilby.pdf)
- Allard et al., *Stochastic weather generators: an overview of weather type models* (2015): [PDF](https://numdam.org/item/JSFS_2015__156_1_101_0.pdf)
- *Modeling daily rainfall using a semi-Markov representation of circulation pattern occurrence* (1991): [ScienceDirect](https://www.sciencedirect.com/science/article/pii/002216949190170M)
- *A duration-augmented binary Markov chain for rainfall occurrence with long dry spells* (2026): [arXiv HTML](https://arxiv.org/html/2605.20399) / [HAL](https://hal.science/hal-05616955v1)
- Aszyk, *Hybrid Weather Simulation System for Real-Time Rendering* (CESCG 2026): [abstract](https://cescg.org/cescg_submission/hybrid-weather-simulation-system-for-real-time-rendering) / [PDF](https://cescg.org/wp-content/uploads/2026/04/Aszyk-Hybrid-Weather-Simulation-System-for-Real-Time-Rendering-1.pdf)
- Steele, Lea & Flood, *Fast Splittable Pseudorandom Number Generators* (OOPSLA 2014): [PDF](https://gee.cs.oswego.edu/dl/papers/oopsla14.pdf)
- Salmon et al., *Parallel Random Numbers: As Easy as 1, 2, 3* (SC 2011): [PDF](https://thesalmons.org/john/random123/papers/random123sc11.pdf), DOI [10.1145/2063384.2063405](https://doi.org/10.1145/2063384.2063405)
- O'Neill, *PCG: A Family of Simple Fast Space-Efficient Statistically Good Algorithms for Random Number Generation* (2014): [PDF](https://www.cs.hmc.edu/tr/hmc-cs-2014-0905.pdf)
- Fiedler, *Fix Your Timestep!*: [gafferongames.com](https://gafferongames.com/post/fix_your_timestep/)
- Bevy fixed timestep: [`FixedUpdate`](https://docs.rs/bevy/latest/bevy/app/struct.FixedUpdate.html), [`Fixed`](https://docs.rs/bevy/latest/bevy/time/struct.Fixed.html)

**In-repo references**

- [biome.rs](/home/devank/Projects/that%20one%20rpg%20game/crates/terrain_smooth/src/biome.rs) — biome enum, `biome_weights_coupled`, `CLIMATE_BAND`, `WHITTAKER_SIGMA`, `ELEV_BAND`
- [field.rs](/home/devank/Projects/that%20one%20rpg%20game/crates/terrain_smooth/src/field.rs) — `climate_point`, `climate_and_elev_at`, `biome_at`
- [sky_pass.rs](/home/devank/Projects/that%20one%20rpg%20game/src/sky_pass.rs) — `SkyState` fields, day factors, sun/moon dirs
- [sky.rs](/home/devank/Projects/that%20one%20rpg%20game/src/smooth_terrain/sky.rs) — sky pass uniforms, cloud shadows, fireflies, night tint
- [runtime.rs](/home/devank/Projects/that%20one%20rpg%20game/src/smooth_terrain/runtime.rs) — `WALK_SPEED`, view size, TILE_PX, plugin wiring
- [shader_fx.rs](/home/devank/Projects/that%20one%20rpg%20game/src/smooth_terrain/shader_fx.rs) — wind uniforms (`time_and_wind`, `wind_gust`)
- [foliage_sway.wesl](/home/devank/Projects/that%20one%20rpg%20game/src/smooth_terrain/shaders/foliage_sway.wesl) — existing wind/gust shader formula
- [biome-blending.md](/home/devank/Projects/that%20one%20rpg%20game/docs/biome-blending.md) — measured blend-band widths
