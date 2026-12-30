# Weather × Biomes × Ecology — Research & Implementation Brief

**Status:** research only — no source files were modified.
**Target:** the open-world game (`--bin terrain`) built on `crates/terrain_smooth`, Rust / Bevy 0.20.
**Date:** 2026-12-28.

**Addendum (later the same day):** a concurrent lane landed a std-only weather core at `src/weather.rs` (exported as `pub mod weather` in `src/lib.rs`). Section 11 reconciles this brief with that shipped module. Where the two differ, prefer the shipped module's data model for core state and use this brief for ecology, signature moments, day/night, HUD/accessibility and tuning — do not build a second weather core.

This brief answers four questions:

1. What weather belongs to each of the game's nine actual biomes, and how do we keep weather local and authored instead of a global dice roll?
2. How should weather gate / animate the entities that already exist (fireflies, fish, crabs, frogs, dragonflies, props, world-life)?
3. Which gameplay hooks fit an early, cozy RPG now, and which should stay clean extension points?
4. How do we couple weather with day/night, and how do we present it readably and accessibly?

---

## 0. Bottom line

- **There is no single "global weather".** Sample a **world-anchored weather field** (drifting noise) at the local position, then translate it through a **per-biome profile** (weights, time-of-day multipliers, temperature phase). The same front that is a downpour in the Rainforest is a dust haze in the Desert and a snow squall in the Snowy Alpine. That is the "one sky, local expression" model.
- **The game has nine biomes, not the assumed list.** They are `EmeraldMeadow`, `AutumnWoodland`, `BorealTaiga`, `SnowyAlpine`, `GloamfenMarsh`, `SunlitSavanna`, `SunbakedDesert`, `Rainforest`, `HighlandRock`. **Coast/beach and lake/ocean are hydrology overlays, not biomes** (`Sample::coast`, `is_beach`, `water_scene_for`). Boreal Taiga and Highland Rock need their own weather identities; coast gets a `coastal` modifier on top of whichever biome it borders.
- **One source of truth for everything on screen.** `WeatherState` (smoothed local sample) drives the sky, precipitation, wind/sway, wetness/snow, firefly density, fauna activity, and the HUD. Every consumer reads the same resource; nothing rolls its own weather.
- **Do not spawn weather ambience around the explorer.** Rain is a camera/screen-space overlay; snow, leaves, petals, dust and splashes live on hashed **world-space cells** around the camera/view (the same pattern the fireflies already use). Only player-caused splashes (steps in a puddle) may originate at the player's feet.
- **Implement now:** weather core + per-biome weights, sky/cloud/wind/fog coupling, HUD badge, world-anchored rain/snow/leaf/petal particles, wetness + puddles + rain-darkened surfaces, firefly weather gating, fauna activity factors (frog chorus after rain, fish surface feeding, dragonflies gone in rain, crabs before rain, fish slow in storms), wind driving the existing foliage sway, footstep puddle splashes. **Later:** fire spread/extinguishing (no fire objects or fire simulation exist yet), projectile wind drift (no projectiles yet), snow movement penalty, warmth/hypothermia, seasons, weather-driven NPC schedules/quests.
- **Cozy means "telegraphed and atmospheric", not lethal.** No damage, no lightning strikes on the player by default, no punishing cold. Storm, cold and heat are expressed as *comfort* states and world mood first.

---

## 1. Local ground truth

### 1.1 The nine biomes and their climate boxes

From `crates/terrain_smooth/src/biome.rs` (`Biome`, `LOWLAND_BOXES`, `biome_weights_coupled`, `WHITTAKER_SIGMA = 0.045`, `CLIMATE_BAND = 0.028`, `ELEV_BAND = 0.110`). Biome borders are deliberately soft (roughly 100–250 px hand-over bands), which is ideal for weather blending.

| # | `Biome` | Classification in `biome_weights_coupled` | Character |
|---|---------|--------------------------------------------|-----------|
| 0 | `EmeraldMeadow` | lowland: t 0.38–0.60, m ≥ 0.36 | Temperate moist meadow, oak/bush/wildflowers |
| 1 | `AutumnWoodland` | lowland: t 0.38–0.60, m < 0.36 | Cool-temperate dry woodland, autumn oaks, leaf litter |
| 2 | `BorealTaiga` | lowland: t < 0.38 (any moisture) | Cold conifer forest, pines, deadwood |
| 3 | `SnowyAlpine` | overlay: elevation ≥ 0.58 and t < 0.44 | Snow pines, rock, snow drifts |
| 4 | `GloamfenMarsh` | overlay: water-table ≥ 0.46, m ≥ 0.34, t < 0.82, elevation < 0.32 | Wetland, dead trees, reeds, glowcaps, blackwater |
| 5 | `SunlitSavanna` | lowland: t > 0.60, m 0.34–0.64 | Hot grass/scrub, acacias |
| 6 | `SunbakedDesert` | lowland: t > 0.60, m < 0.34 | Hot arid, cacti, sandstone, dead trees |
| 7 | `Rainforest` | lowland: t > 0.60, m ≥ 0.64 | Hot wet, jungle trees, reeds, glowcaps |
| 8 | `HighlandRock` | overlay: elevation ≥ 0.48 and steep; plus cold-highland fallback | Exposed rock, pines, grass, lichen |

**Temperature mapping (approximate, for weather authoring).** `crates/terrain_smooth/src/field.rs::climate_core` converts `theta` to degrees roughly as `t_c ≈ -8 + 38·theta` before local lapse/coast moderation and quantile calibration; `climate_point` returns the calibrated `(theta, moisture)`. Use `mean_c = -8 + 38 * terrain.climate_point(x, y).0` as a starting point, then add diurnal and weather offsets (Section 2.7). Thresholds: 0.38 ≈ 6.4 °C, 0.60 ≈ 14.8 °C. This gives Taiga a cold base, Meadow/Autumn a mild base, and Savanna/Desert/Rainforest a warm base. Cold-snap/heat adjustments and diurnal amplitude do the rest.

**No `Coast` biome.** `Sample::coast` in `field.rs`: `> 0` water, and `is_beach(s)` is true for `-0.078 < coast ≤ 0` (the painted beach margin); lower values are inland. The stale comment on `Sample::coast` says `-0.16`, but the painter and `is_beach` use `-0.078`. `coast_signed_at(x,y) > 0` is water. `world_life::water_scene_for(biome, coast)` maps coastal water to `WaterSceneKind::Beach` (except GloamfenMarsh → `Swamp`) and inland water to Pond / Cenote / River / Swamp depending on biome. Weather should therefore apply a **coastal modifier** (sea fog, sea breeze, storm swell, salt spray) on top of the biome's weather, not introduce a tenth biome.

**No seasons, no calendar.** `SkyState` has `time_of_day` (0 = midnight, 0.25 = sunrise, 0.5 = noon, 0.75 = sunset) and a 300 s default day. Weather currently has no storage of day count. To make multi-day wet/dry spells and later seasons possible, add a `day: u32` to `SkyState` (increment on `time_of_day` wrap) or a separate `WorldClock`.

### 1.2 Existing entities and systems that weather can touch

| System | Where | Current behaviour | Weather seam |
|---|---|---|---|
| Biome + climate | `crates/terrain_smooth/src/biome.rs`, `field.rs` (`climate_point`, `rain_at`, `coast_signed_at`) | Static climate fields; `rain_at(x,y)` is a 0..1 orographic rainfall field | Local temperature, static rainfall bias, coastal modifier |
| Props | `biome.rs` `PropKind` (14: `Oak`, `AutumnOak`, `Pine`, `SnowPine`, `Acacia`, `JungleTree`, `DeadTree`, `Cactus`, `Rock`, `Bush`, `FlowerClump`, `GrassTuft`, `Reeds`, `Glowcap`), `props.rs` deterministic scatter | Baked once per tile; every prop is a `Mesh2d` with `FoliageMaterial` and per-species `sway_amp`; `foliage_sway.wesl` handles wind, rim light, glowcaps | Add wetness/snow/rain-flatten uniforms to `FoliageMaterial`; drive existing `wind_strength`; per-species leaf/petal emission |
| World-life (static) | `src/smooth_terrain/world_life.rs` (`collect_tile_life`, `LifeKind::{Rock, Reed, Lily}`) | Procedural water rocks, shore stones, reeds, lotus lilies, dry reeds, beach finds. Ground reeds/rocks join the prop shader pipeline; floating lilies and underwater fish are plain sprites | Wetness/snow for shader-driven ground life; lilies/fish sprites need system-level or shader-level handling; lily bloom is currently static |
| Live fauna | `src/smooth_terrain/water_live.rs` (`FaunaKind::{Koi, Minnow, BogFish, Crab, Dragonfly, Frog}`, `fauna_node_at`, `kind_allowed_in`, `update_live_fauna`) | Deterministic, seed-stable homes on an 80 px lattice; streamed within 560 px, despawned at 760 px; 28 px wander leash; **no weather awareness** | Weather **activity factor** + shelter behaviour per actor; keep homes deterministic |
| Legacy critters | `src/critters.rs` (`CritterKind::{Frog, Turtle, Strider, Dragonfly, Crab}`) | Used by the fixed water-scene app; **not** wired into `--bin terrain` | Mirror the same activity rules if those scenes ever get weather |
| Fish species (fixed scenes) | `src/waterflock.rs` (`FishSpecies::{ShallowKoi, Minnow, DeepKoi, Fantail, Loach, Eel, Tadpole}`) | Fixed-scene shoals | Optional weather-gated surface activity later |
| Fireflies | `src/smooth_terrain/sky.rs::sync_fireflies` | 192 HDR sprites, 56 px hashed world cells, 28% occupancy, visible when `cfg.all_fx && cfg.fireflies && glow > 0.08`; `glow = night + 0.55·twilight`. **Same density everywhere** | Multiply cell occupancy by biome density × weather factor; temperature/humidity; keep world-anchored cells |
| Sky / day-night | `src/sky_pass.rs::SkyState` (`time_of_day`, `auto_cycle`, `day_length_secs = 300`, `cloud_coverage = 0.53`, `cloud_wind = (7, 2.5)`, `cloud_time`, `clock_label`; no day counter); `src/smooth_terrain/sky.rs`; `src/sky_pass.wesl` | Sun/moon, stars, cloud coverage/wind, cloud-shadow map, night tint; `moon_visibility()` is purely geometric | Drive `cloud_coverage`/`cloud_wind` from smoothed weather; hide stars/moon with cloud+precip; fog/dimming; need `day` |
| Wind / foliage sway | `src/smooth_terrain/shader_fx.rs::TerrainFxConfig.wind_strength` (manual, default 1.0, clamped 0–3 via `Y`/`M`); `foliage_sway.wesl` | Manual wind; gusted by a 0.45 Hz sine; world-space dispersion; species differences | `effective_wind = manual × f(weather_wind)`; add wind direction & rain flattening |
| Cloud shadow / atmosphere | `src/smooth_terrain/shaders/cloud_shadow.wesl`, `atmosphere.wesl`; `shader_fx.rs` | Cloud shade composite; atmosphere pass with glow pools, god rays, bloom | Fog density, storm dimming, lightning glow; all screen/world anchored |
| Player FX | `src/smooth_terrain/fx.rs` (`PlayerFxSim`, `FxAnim` incl. `Drop`, `Ring`, `LeafTumble`, `Leaf`, `Blade`, `Grit`, `Snow`, `Pollen`, `Fly`, `Mist`, streak frames) | Fully player-caused bursts; `AmbientFlavor` API exists for previews but the runtime deliberately no longer requests ambient motes | Wet-footstep splashes (allowed: player-caused); reuse atlas frames for a **separate** world-anchored weather emitter |
| Old wet/puddle shading | `src/world_shader.wesl` (legacy fixed-scene shader) | Wet-sand/wet-rock/puddle sky reflections, AO, haze — **not ported** to the open world (README known limits) | Port the puddle/wet-layer math into the open-world surface pass, driven by weather wetness |
| Flame/light slot | `src/smooth_terrain/shader_fx.rs` | No campfires/lanterns/torches in the open world; the `bonfire` light uniform in `AtmosphereUniforms` is parked at `-9999`; only glowcaps are emissive | Add a `Flame`/`WeatherExposure` concept when fire objects arrive; rain douses uncovered flames |
| HUD | `src/smooth_terrain/runtime.rs::update_hud` (`SmoothHud`, `HudRoot`) | Text lines: seed/biome/water/zoom/FPS, controls, Time `HH:MM` + cycle, FX summary | Add a compact weather badge widget, not more dev text |
| Audio | none found in the repo | No audio system yet | Treat rain/wind/thunder audio as extension points |
| Combat/projectiles | none yet | No arrows/camping/fire simulation | Keep wind-drift and wetness-flammability as clean APIs now |

### 1.3 Hard project constraints

- **No ambient particles or critters following the player.** Stated in `README.md` (Player FX / Shader FX sections) and repeated in `src/smooth_terrain/runtime.rs` and `docs/player-animation-fx.md`: the old per-biome `AmbientFlavor` (pollen, leaves, mist, snow, marsh fireflies, fluff, sand wisps, rainforest motes, highland grit) was deliberately removed from the runtime because it followed the explorer; the API remains for previews. Weather ambience must be **world/screen anchored** — the existing firefly hashed-cell pattern is the reference implementation. Player-caused splashes (step in puddle) are fine, since they originate from a player action.
- **Palette-safe lighting.** README: tints and shading stay neutral in luminance; no cool blue ambient wash; wet/cloud/night darkening multiplies luminance rather than hue. Snow whitening should blend toward the biome palette's own lightest tones (`BiomeDef::ground[4..=5]`, e.g. SnowyAlpine `[240,246,252]` / `[255,255,255]`), not a uniform pure white.
- **Everything is deterministic per seed.** Terrain, props, world-life, fauna homes and firefly cells are hash/noise based (no sequential PRNG). Weather should follow the same rule: no mutable random state; pure function of seed, position, clock.
- **Verification culture.** The README notes the user gives GUI feedback after playing; verification here is headless tests + static previews, plus the dev-only `TERRAIN_SHOT` harness for weather screenshots.

---

## 2. Weather model: authored per biome, local per place

### 2.1 The design in one paragraph

A slow, world-anchored noise field `u(x, y, t)` drifts with the wind. Each biome has a **profile** that turns `u` into a weather kind using weighted ranges, modified by the hour of day and by temperature. The sampled kind resolves to **continuous targets** (cloud, precipitation, fog, dust, lightning, wind, temperature). A runtime resource smooths those targets over time so clouds never pop and rain can build. Every system reads the same smoothed local sample. Because `u` is spatial, two places in the same biome can have different weather; because weights are authored per biome and hour, a front expresses itself differently in each biome; because `u` drifts, weather systems move across the land.

### 2.2 Types

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WeatherKind {
    Clear, Fair, Overcast, Fog,
    Drizzle, Rain, Downpour, Thunderstorm,
    Snow, SnowSquall,
    Windy, HeatHaze, DustStorm, Sunshower,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrecipPhase { None, Rain, Snow, Sleet }

#[derive(Clone, Copy, Debug, Default)]
pub struct WeatherSample {
    pub kind: WeatherKind,
    pub cloud: f32,      // 0..1
    pub precip: f32,     // 0..1 intensity
    pub phase: PrecipPhase,
    pub fog: f32,        // 0..1 low-visibility density
    pub dust: f32,       // 0..1 airborne dust/sand
    pub lightning: f32,  // 0..1 flash potential this second
    pub wind: f32,       // 0..1 normalized (0 = calm, 1 = gale)
    pub wind_dir: Vec2,  // world-space unit vector (x east, y south)
    pub temp_c: f32,
    pub wetness: f32,    // 0..1 smoothed surface wetness (Section 3.6)
    pub snow_cover: f32, // 0..1 smoothed snow depth (Section 3.6)
}
```

`WeatherKind` is the *label* for HUD, weights and gating; the continuous fields do the actual driving. This avoids discrete popping (a `Rain → Downpour` label change simply raises `precip`).

### 2.3 Where the weather comes from (pure sampling)

```rust
// Called at a world position; cheap enough for every actor, or cache a 128 px grid at 4 Hz.
pub fn sample(terrain: &SmoothTerrain, x: f32, y: f32, clock: &WeatherClock) -> WeatherTarget
```

1. **Front field** (reuse `crates/terrain_smooth/src/noise.rs::fbm`, which returns roughly −1..1):
   ```rust
   let t = clock.total_hours;                 // from SkyState days + time_of_day
   let drift = wind_dir * t * WIND_DRIFT_PX_PER_HOUR; // weather systems travel with wind
   let n = fbm(seed ^ 0x5754_4845, (x + drift.x) / 1800.0 + t * 0.013, (y + drift.y) / 1800.0 - t * 0.007, 4, 0.5);
   let u = (n * 0.5 + 0.5).clamp(0.0, 0.999);
   ```
   Primary wavelength ≈ 1800 px, with octaves adding ~600 px structure. `rain_at(x, y)` (0..1) can bias the wet end: `u_rain = clamp(u + 0.22 * (terrain.rain_at(x,y) - 0.5), 0, 1)` (recommended only for precipitation kinds; keeps same-biome variation without duplicating the biome classification).
2. **Hour and biome:** `hour = 24 * clock.time_of_day`, `profile = biome_weather_profile(terrain.biome_at(x, y))`.
3. **Build a weighted wheel:** start from the profile's 14 weights (tables below), apply the hour-of-day multipliers, apply temperature phase conversion (2.7), apply the `rain_at` bias (above), zero out impossible kinds (e.g. `HeatHaze` outside hot midday, `DustStorm` outside dry biomes/phases). Order the wheel so related kinds are adjacent (`Clear, Fair, Overcast, Fog, Drizzle, Rain, Downpour, Thunderstorm, Snow, SnowSquall, Windy, HeatHaze, DustStorm, Sunshower`).
4. **Pick:** `kind = wheel.select(u_rain)`.
5. **Resolve:**
   - `cloud/precip/fog/dust/lightning/wind` targets from the per-kind table in 2.4.
   - `temp_c` from 2.7.
   - `wind_dir` from a slow, large-scale noise vector or a daily seeded direction; use the same vector for cloud drift, snow/leaf drift, rain slant and later projectiles.
   - `phase` from temperature: `Snow` below −1 °C, `Sleet` in [−1, 2), `Rain` above 2 °C. Never snow in the Desert or Rainforest; never rain when the only precipitation kind is `Snow` and temp < −1 °C (convert to `Snow`/`SnowSquall`).
6. **Forecast (optional, later):** evaluate the same function at `t + 3 h` (with `u` advected by wind) and show the icon. No mutable RNG, so a forecast is free.

**Hysteresis and smoothing.** The field is continuous, but a `kind` label can still flip near a wheel boundary. In `WeatherState`, hold the current kind for at least 20 s unless the new kind's cumulative region exceeds the old by more than 8% of the wheel; render from smoothed continuous targets. This costs no determinism.

**Do not re-roll per frame.** `WeatherState` caches the target sample at 2–4 Hz and smooths every frame.

### 2.4 Per-kind continuous targets

| Kind | cloud | precip | phase | fog | dust | lightning | wind (0..1) | ΔT (°C) | diurnal × |
|---|---:|---:|---|---:|---:|---:|---:|---:|---:|
| Clear | 0.06 | 0.00 | None | 0.00 | 0.00 | 0.0 | 0.10 | +0.5 | 1.25 |
| Fair | 0.28 | 0.00 | None | 0.00 | 0.00 | 0.0 | 0.22 | 0.0 | 1.00 |
| Overcast | 0.78 | 0.00 | None | 0.08 | 0.00 | 0.0 | 0.28 | −0.8 | 0.65 |
| Fog | 0.55 | 0.00 | None | 0.85 | 0.00 | 0.0 | 0.05 | −0.8 | 0.50 |
| Drizzle | 0.72 | 0.25 | from temp | 0.15 | 0.00 | 0.0 | 0.20 | −0.6 | 0.60 |
| Rain | 0.90 | 0.55 | from temp | 0.18 | 0.00 | 0.0 | 0.35 | −1.5 | 0.55 |
| Downpour | 0.97 | 0.90 | from temp | 0.25 | 0.00 | 0.0 | 0.50 | −2.5 | 0.50 |
| Thunderstorm | 1.00 | 0.85 | from temp | 0.20 | 0.00 | 1.0 | 0.75 | −1.8 | 0.60 |
| Snow | 0.90 | 0.55 | Snow | 0.25 | 0.00 | 0.0 | 0.25 | −1.2 | 0.60 |
| SnowSquall | 0.98 | 0.95 | Snow | 0.65 | 0.00 | 0.0 | 0.85 | −3.0 | 0.45 |
| Windy | 0.42 | 0.00 | None | 0.05 | 0.00 | 0.0 | 0.80 | −0.4 | 0.90 |
| HeatHaze | 0.08 | 0.00 | None | 0.10 | 0.00 | 0.0 | 0.12 | +3.0 | 1.30 |
| DustStorm | 0.70 | 0.00 | None | 0.30 | 0.85 | 0.0 | 0.90 | −2.0 | 1.00 |
| Sunshower | 0.45 | 0.35 | Rain | 0.05 | 0.00 | 0.0 | 0.25 | +0.3 | 1.00 |

- **Temperature phase** overrides the phase column; rain/sleet/snow labels should follow temperature, not the kind name.
- **Lightning**: `Thunderstorm` sets potential to 1.0, but actual flashes are scheduled (2.9) and always go through the accessibility filter (Section 6).
- **Snow** only when local `temp_c < 1 °C`; **sleet** in [−1, 2) for rain-family kinds; **HeatHaze** only if `temp_c > 24 °C` and hour in 10:00–17:00; **DustStorm** only in `SunbakedDesert` / `SunlitSavanna` (dry phase) / rarely `HighlandRock` scree, and only when `wind > 0.5`; **Sunshower** needs sun above horizon + warm rain (Meadow, Rainforest, Marsh, Savanna, Autumn).

### 2.5 Biome weather weights (relative %, before hour/temperature modifiers)

Column order: **Meadow, Autumn, Taiga, Alpine, Marsh, Savanna, Desert, Rainforest, Highland**. Each column sums to 100. These are the authored base palettes.

| Kind | Meadow | Autumn | Taiga | Alpine | Marsh | Savanna | Desert | Rainforest | Highland |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Clear | 22 | 24 | 12 | 16 | 8 | 26 | 30 | 4 | 12 |
| Fair | 34 | 22 | 14 | 12 | 12 | 22 | 29 | 16 | 16 |
| Overcast | 12 | 14 | 20 | 16 | 20 | 8 | 4 | 20 | 16 |
| Fog | 5 | 4 | 6 | 4 | 22 | 1 | 0 | 5 | 12 |
| Drizzle | 8 | 8 | 4 | 0 | 12 | 4 | 0 | 8 | 3 |
| Rain | 9 | 6 | 4 | 0 | 10 | 6 | 2 | 20 | 14 |
| Downpour | 2 | 1 | 0 | 0 | 4 | 4 | 1 | 16 | 2 |
| Thunderstorm | 3 | 2 | 1 | 0 | 6 | 9 | 2 | 8 | 2 |
| Snow | 1 | 2 | 24 | 30 | 1 | 0 | 0 | 0 | 6 |
| SnowSquall | 0 | 0 | 4 | 14 | 0 | 0 | 0 | 0 | 2 |
| Windy | 2 | 15 | 9 | 8 | 2 | 8 | 10 | 0 | 14 |
| HeatHaze | 0 | 0 | 0 | 0 | 0 | 6 | 14 | 1 | 0 |
| DustStorm | 0 | 0 | 0 | 0 | 0 | 4 | 8 | 0 | 0 |
| Sunshower | 2 | 2 | 2 | 0 | 3 | 2 | 0 | 2 | 1 |
| **Sum** | **100** | **100** | **100** | **100** | **100** | **100** | **100** | **100** | **100** |

Notes:
- Taiga's Snow weight converts to Drizzle/Rain when a warm spell pushes local temp above 3 °C; its 2% Sunshower is effectively a cold-sun "ice glitter" morning.
- Alpine has no liquid precipitation weight; any rain-family kind that would be selected converts to Snow (or, in a rare warm spell, light Snow). Its Clear weight covers diamond-dust mornings.
- Desert's Rain/Downpour/Thunderstorm total 5%: rare, memorable events. DustStorm 8% plus HeatHaze 14% gives the desert its own "weather".
- Rainforest's Rain+Downpour+Thunderstorm = 44% and Drizzle 8%: wet is the norm, clear breaks are the novelty.
- Marsh Fog 22% plus strong dawn multipliers is intentional: fog is the Gloamfen's identity, not a rare accident.
- Savanna weights represent the **wet phase**; in the dry phase (season hook, or a slow 5–9 day dry spell) shift Rain/Downpour/Thunderstorm/Sunshower weights to HeatHaze/DustStorm and keep a small "first rains" event (Section 8).

### 2.6 Time-of-day multipliers

Multipliers apply to the base weights before temperature filtering and normalization. They are intentionally large for signature states; the wheel re-normalizes, so the effect is "shift the odds", not "force".

| Window (`time_of_day`, 24 h) | Multipliers / rules |
|---|---|
| 00:00–04:30 deep night (`0.00–0.19`) | Clear ×1.25; Fog ×1.5; Snow ×1.2; Thunderstorm ×0.2; HeatHaze ×0; Sunshower ×0 |
| 04:30–07:00 dawn (`0.19–0.29`) | Fog ×3.0 (but 0 if wind > 0.5); Drizzle ×1.3; Clear ×0.7; Sunshower ×0.3; Thunderstorm ×0.2; HeatHaze ×0 |
| 07:00–10:00 morning (`0.29–0.42`) | Fog ×1.6 (decays after sunrise); Sunshower ×1.5; Clear ×1.1; HeatHaze ×0 until 10:00 |
| 10:00–14:00 midday (`0.42–0.58`) | HeatHaze ×6.0; DustStorm ×1.4; Thunderstorm ×1.5; Sunshower ×1.2; Fog ×0.15 |
| 14:00–18:00 afternoon (`0.58–0.75`) | Thunderstorm ×2.5; Downpour ×1.8; DustStorm ×1.8; SnowSquall ×1.6; Windy ×1.3; HeatHaze ×2.0 until 0.68, then ×0.5; Fog ×0.15 |
| 18:00–21:00 dusk (`0.75–0.875`) | Sunshower ×0.7; Fog ×1.2; Clear ×1.0; Thunderstorm ×0.6; Snow ×1.1 |
| 21:00–24:00 night (`0.875–1.00`) | Clear ×1.25; Fog ×1.6; Snow ×1.2; Thunderstorm ×0.25; HeatHaze ×0; DustStorm ×0.2; Sunshower ×0 |

Additional local rules:
- **Radiation fog** (Marsh, Meadow valleys, Taiga, Highland, lake/coast): Fog weight ×2.0 when the previous hours were Clear/Fair, wind < 0.35, and local wetness > 0.35. This makes the "dawn mist after a clear damp night" feel earned.
- **Convective storms** (Rainforest, Savanna wet phase, Marsh summer, Meadow rare): Thunderstorm and Downpour weights ×1.5 when `temp_c > 22 °C` and the afternoon window is active. No thunderstorms in SnowyAlpine/Highland unless a rare warm spell.
- **Afternoon sea breeze** (coastal modifier): wind target +0.12, more Thunderstorm/Pour in coastal Savanna/Rainforest/Meadow.
- **Night storms** are rare on purpose (Thunderstorm ×0.25 after 21:00); any night lightning is distant sheet lightning, handled by the accessibility filter.

### 2.7 Temperature

```rust
let theta = terrain.climate_point(x, y).0;
let mean_c = -8.0 + 38.0 * theta;
let d = diurnal_curve(clock.hour); // 0 at ~05:00, 1 at ~14:30, smooth
let temp_c = mean_c + 0.5 * DIURNAL_RANGE[biome] * d * amp_mult(kind) + delta_T(kind);
```

| Biome | Mean °C (authoring target) | Diurnal range (°C) | Notes |
|---|---:|---:|---|
| EmeraldMeadow | 7–15 | 8 | Mild; snow only in cold snaps |
| AutumnWoodland | 6–14 | 9 | Crisp; frequent overnight frost near 0–2 °C |
| BorealTaiga | −4–4 | 7 | Long winter feel; warm spells reach 10–18 °C |
| SnowyAlpine | −12–−2 | 9 | Below freezing most days; wind chill omitted in v1 |
| GloamfenMarsh | 8–18 | 5 | Humid; small swing; overnight condensation keeps wetness floor |
| SunlitSavanna | 19–29 | 11 | Strong day/night contrast |
| SunbakedDesert | 22–32 | 14 | Hot days, cool-to-cold clear nights |
| Rainforest | 22–30 | 5 | Very small swing; rain cools briefly by 2–4 °C |
| HighlandRock | 0–8 | 8 | Near-freezing nights; sleet/snow possible any month |
| Coastal modifier | — | ×0.6 | Sea moderates daily range |
| Snow/overcast modifier | — | — | Overcast/rain/snow already cut diurnal amplitude via the table above |

- `diurnal_curve` should be 0 just before sunrise (~05:00 = 0.21) and 1 mid-afternoon (~14:30 = 0.604), smooth and non-cosine (cosine symmetric would put the minimum at ~02:00). A simple smoothstep rise 04:30→14:30 and fall 14:30→05:00 next day is fine.
- Weather `delta_T` comes from the table in 2.4; apply it with a 20–30 s smoothing time constant so the HUD doesn't jump when a cloud passes.
- **Do not apply gameplay damage from temperature in v1.** See Section 5.
- Temperature units in HUD: whole °C by default; add a °F option (see Section 6).

### 2.8 Signature moments per biome

These are the "I know where I am" beats. Most are achieved by weights + hour rules + continuous fields; the few that need a distinct visual event are listed with a trigger.

| Biome | Signature moment | Trigger | Effect |
|---|---|---|---|
| Emerald Meadow | Dawn valley mist | Dawn + previous night Clear/Fair + wind < 0.4 + water/wet ground nearby | Fog target 0.35–0.5 for ~40 s, burns off after sunrise |
| Emerald Meadow | Spring sunshower + rainbow | Sunshower kind + sun above horizon; rainbow after rain ends while sun is low | Rain with sun glints; rainbow arc 42° around anti-solar point |
| Emerald Meadow | Petal drift | Windy/Drizzle with wind 0.35–0.65, FlowerClump/meadow density in view | World-cell petals (FlowerClump colours: `detail_a` `[252,230,142]`, `detail_b` `[246,160,182]`) |
| Autumn Woodland | Leaf-gale | Windy + wind > 0.72 | Leaf particle density ×3–4, canopy sway ×1.5, gust audio later |
| Autumn Woodland | Golden fog | Dawn Fog with low sun | Warm shaft through trunks; leaf-fall continues slowly |
| Autumn Woodland | Crisp starry frost | Night Clear + temp < 3 °C | Frost sparkle on grass, max star visibility; breath puffs are optional (see player-follower rule) |
| Boreal Taiga | Aurora night | Night + Clear + temp < −5 °C + cloud < 0.15 | Add a subtle aurora band in the sky pass (green/teal), 25% of qualifying nights |
| Boreal Taiga | Snow-muffled hush | Snow + wind < 0.2 | Fewer drifting particles, shorter audio later, low fog; snow caps on pines |
| Boreal Taiga | Thaw drizzle | Temperature rises above 3 °C during a Snow slot | Snow converts to Drizzle/Rain visuals; wetness rises, snow cover melts faster |
| Snowy Alpine | Snow squall | SnowSquall kind (weight 14%, afternoon ×1.6) | Fog 0.65, wind 0.85, heavy snow; lasts 30–50 s then clears abruptly to blue |
| Snowy Alpine | Diamond dust / sun dogs | Morning Clear + temp < −8 °C | Tiny sparkling ice particles around the sun direction; optional ring/sun-dog in sky pass; no gameplay |
| Snowy Alpine | Blue-hour after squall | SnowSquall → Clear in dusk window | High-contrast crisp light, long shadows, rime highlights |
| Gloamfen Marsh | Dawn mist over blackwater | Dawn + wetness floor + low wind | Fog 0.75–0.9 patchy over water; fireflies linger 30–60 s into dawn |
| Gloamfen Marsh | Fen thunder | Afternoon Thunderstorm in warm half | Slow cloud-to-cloud flashes (no ground strike), distant rumble, rain rings on water |
| Gloamfen Marsh | Will-o'-wisp / glowcap bloom | Damp night (wetness > 0.6) + Clear/Fair + low wind | Glowcap glow +15–25%, fireflies ×1.3, faint drifting marsh mist sprites |
| Sunlit Savanna | Wet-season first rains | First Thunderstorm/Downpour after ≥3 dry slots (dry phase) | Petrichor/steam after rain, wet grass darkening, puddles, frog chorus, rainbow chance |
| Sunlit Savanna | Grass waves | Windy + dry grass | Wide travelling sway bands, seed/fluff cells |
| Sunlit Savanna | Dry-season dust devils | HeatHaze + wind 0.25–0.6 + dry phase | Small world-cell dust columns (1–3 visible), no gameplay |
| Sunbaked Desert | Midday heat shimmer | HeatHaze + temp > 28 °C + sun high | Screen-space low-amplitude heat distortion near horizon; HUD label "Heat haze"; shade relief later |
| Sunbaked Desert | Haboob | DustStorm (8%) preceded by a 20 s Windy ramp | Dust wall from windward horizon: dust target → 0.85, sun dims, temp drops 2–3 °C, visibility down |
| Sunbaked Desert | Desert rain | Rain/Drizzle/Downpour (≤3%) | Wet sand darkens, brief puddles, petrichor; optional rare flower bloom later |
| Sunbaked Desert | Cold starry night | Night Clear after a hot day | Big diurnal drop; brightest stars/moon; optional shiver idle later |
| Rainforest | Afternoon cloudburst | Downpour in 14:00–18:00 window | Strong rain, horizon veil, immediate canopy drip when it eases |
| Rainforest | Rain-shaft & sun gap | Sunshower + sun above horizon | Visible sunlit rain, highlight glints; optional rainbow |
| Rainforest | Steam & drip | First 30 s after rain ends, wetness high | Low mist patches under canopy; drip cell emitters continue 30–60 s; wet green saturation |
| Rainforest | Firefly dusk after rain | Dusk after rain, temp > 10 °C | Fireflies ×1.4 for the first 30 s of dusk; frogs chorus |
| Highland Rock | Cloud cap / mist pouring over crags | Fog + elevation | Fog denser above ~mid-elevation; wisps spill down windward slopes |
| Highland Rock | Rime dawn | Clear morning + temp < 0 °C + wetness from previous day | White highlights on rocks/grass; sparkle particles |
| Highland Rock | Wind-whipped rain | Rain + wind > 0.6 | Rain slant ×1.8, spray cells, rapid cloud drift |

**Coastal / lake overlay** (apply on top of biome weather):
- **Sea fog at dawn** (`coast > 0` within ~400 px or player on beach): Fog weight ×2.0 at dawn when water is present; fog target 0.8, cold, thick, burns off by mid-morning. This is the marine-layer signature.
- **Sea breeze**: afternoon +0.12 wind, slightly more Sunshower/Thunderstorm on warm coasts.
- **Storm swell**: wind > 0.7 scales the open-water `ambient_swell_amplitude` and crest/foam in `world_water.wesl` (config already exposes `WaterConfig::ambient_swell_amplitude`; the custom `WaterUniforms.ambient_and_grid.x` and `sky_wind` are set in `water_world.rs`). Bump swell ×1.4–1.7 and wave-whitecap threshold down modestly; no gameplay.
- **Rain rings on lakes/rivers/marsh**: shader-only hash rings; do **not** feed every drop into the PDE (perf).
- **Steam on cold lakes at dawn**: world-anchored mist sprite cells only in view; no fog wall over land.

### 2.9 Lightning / thunder policy (if/when visual lightning is added)

- Lightning only from `Thunderstorm`, only when the storm has been active > 15 s and `precip > 0.4`; maximum 1 flash per 3 s (hard cap), default target 1 per 5–12 s.
- No ground strikes at/near the player and no fire ignition in v1. A bolt may be drawn as a 1–2 frame world-anchored sprite somewhere in the visible sky band, not on the explorer. Thunder audio (later) is delayed by distance (`d / 343 m/s` scaled) and is low-passed.
- `HeatHaze`/`DustStorm` never produce lightning. `SnowSquall` can have a rare "thundersnow" glow only if accessibility allows; default off.
- The flash uniform is clamped: no full-white screen; peak luminance delta and area stay under accessibility thresholds (Section 6).

### 2.10 Hysteresis and smoothing constants

| Variable | Rise time constant | Fall time constant | Notes |
|---|---:|---:|---|
| state.cloud | 18 s | 26 s | Clouds build slower than they clear |
| state.precip | 3 s | 6 s | Rain arrives just after clouds darken |
| state.fog | 10 s | 16 s | Fog thickens slowly, burns off a little slower |
| state.dust | 5 s | 9 s | Dust arrives as a wall (preceded by wind) |
| state.wind | 8 s | 10 s | Gust noise added on top (±15%, ~0.45 Hz, match existing `wind_gust`) |
| state.temp_c | 25 s | 25 s | No jumps when a cloud passes |
| wetness | rate-based | rate-based | Section 3.6 |
| snow_cover | rate-based | rate-based | Section 3.6 |
| kind label | hold ≥ 20 s | — | Change only if wheel region advantage > 8%; prevents HUD flicker |

- Read the smoothed state at 4 Hz for non-visual consumers (fauna, HUD) and each frame for shader/sky uniforms.
- Derive **effective wind** for existing foliage:
  `sway_wind = (cfg.wind_strength * (0.35 + 1.65 * state.wind)).clamp(0.0, 3.0)` — with default `cfg.wind_strength = 1.0`, calm ≈ 0.35, fair breeze ≈ 0.9, gale ≈ 1.8. The manual `Y`/`M` control remains a master multiplier. Feed `sky.cloud_wind` as `wind_dir * (4.0 + 9.0 * wind)` (defaults 7, 2.5 → typical 5–11).
- When the sky clock is paused (`P`), weather holds (do not advance `total_hours`); when the time is scrubbed, re-sample immediately. Do not let weather overwrite mood preset/time controls.

---

## 3. Ecology: spawning, activity and reactions

### 3.1 Spawning architecture: deterministic presence, weather-driven activity

The existing fauna is **seed-stable and habitat-gated**: `fauna_node_at` is a pure function of `(seed, cell, terrain)`; actors stream around the explorer (560 / 760 px hysteresis) and stay within a 28 px leash. Weather should **not rewrite homes or roll global spawns**. Instead:

- Add a `WeatherActivity` value per actor (and per critter/fish if needed), computed from the shared local sample:
  ```rust
  let a = ACTIVITY[kind][weather.kind] * time_modifier(kind, hour) * special_modifiers(kind, weather);
  ```
  Interpolate the actor's current activity toward `a` over 2–5 s.
- Activity controls **movement speed, animation cadence, state choice, audio later, and visibility/shelter**. At 0, the animal enters its natural shelter state instead of popping out:
  - Crab → `Burrow` (existing `burrow_depth` / sand crater; already implemented in `critters.rs`, mirrored in the live fauna's state machine).
  - Frog → tuck under lily/reed or submerge at the bank (existing `submerge` concept in `critters.rs`; live fauna needs a simple hide).
  - Dragonfly → perch/hide in reeds.
  - Fish → sink deeper/shade under lilies, slower; Koi/Minnow/BogFish never leave the water; in Downpour/Thunder they hold near the bottom and ripple events drop.
- **Spawn gating** happens only when an actor is first materialised (optional stricter version): if `activity < 0.05` and the kind is one that hides, skip materialising it at its home until activity rises (cache the decision by `(cell, weather_epoch)`); never despawn existing actors except via the existing range hysteresis. This keeps the deterministic ecosystem intact and avoids weather teleporting populations.
- Weather-only visitors (e.g. extra frogs on wet ground after rain, dragonflies at new puddles) are a **later** clean extension: a separate deterministic cell layer keyed by `(seed, weather_epoch)` with hysteresis, never around the player.
- The sampling position for gating: use the |explorer/camera| `WeatherState.local` for everything on screen. All actors within 760 px share the same sky; this avoids actors disagreeing about rain and is cheap. The underlying field is still local per region, so walking changes the weather.
- Determinism tests should assert: same seed + same clock + same position → same sample; weather never changes `fauna_node_at` homes; activity factor clamps to [0, 1.5].

### 3.2 Activity factor matrix for existing live fauna

Columns: **C/F** = Clear/Fair, **O** = Overcast, **Fg** = Fog, **Dz** = Drizzle, **Rn** = Rain, **St** = Downpour/Thunderstorm, **Sn** = Snow, **Sq** = SnowSquall, **Ht** = HeatHaze/DustStorm, **Wd** = Windy/Gale.

| Entity | C/F | O | Fg | Dz | Rn | St | Sn | Sq | Ht | Wd |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Firefly (when `glow > 0.08`) | 1.00 | 0.55 | 0.40 | 0.15 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.25 |
| Koi | 1.00 | 1.10 | 0.90 | 1.15 | 1.35 | 0.55 | 0.60 | 0.20 | 0.70 | 0.90 |
| Minnow | 1.00 | 1.10 | 0.90 | 1.20 | 1.50 | 0.45 | 0.50 | 0.20 | 0.80 | 0.90 |
| BogFish | 1.00 | 1.10 | 0.95 | 1.15 | 1.30 | 0.55 | 0.50 | 0.20 | 0.70 | 0.90 |
| Frog | 0.80 | 1.00 | 1.00 | 1.20 | 0.25 | 0.10 | 0.10 | 0.05 | 0.30 | 0.60 |
| Dragonfly | 1.20 | 0.50 | 0.05 | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | 0.90 | 0.15 |
| Crab | 1.00 | 1.10 | 0.80 | 0.70 | 0.20 | 0.05 | 0.00 | 0.00 | 0.80 | 0.70 |
| Turtle (legacy critters) | 1.00 | 0.80 | 0.70 | 0.40 | 0.20 | 0.05 | 0.10 | 0.00 | 0.80 | 0.80 |
| Strider (legacy critters) | 1.00 | 0.80 | 0.60 | 0.40 | 0.15 | 0.00 | 0.00 | 0.00 | 1.00 | 0.30 |

Values are **activity/visibility multipliers**, not spawn weights. Notes:
- **Fish during rain** rise and feed on the surface (Drizzle/Rain 1.15–1.5×); in downpours and storms they go deep and still (0.45–0.55). In HeatHaze/Dust they hold in shade/deep (0.7–0.8). Snow slows them (0.5–0.6); SnowSquall effectively hides them (0.2). `rain_at`-driven ripples/rings are shader-side and need not know about fish.
- **Frogs after rain**: a global post-rain modifier ×2.0 for 2 in-game hours after a Rain/Downpour/Thunderstorm spell ends while `temp_c > 10 °C`; during rain itself they shelter (0.25). This gives the "frog chorus after a storm" beat without new entities.
- **Dragonflies** need daylight + `temp_c ≥ 16 °C`; they vanish in rain (0.0) and virtually vanish in wind (>0.45 → 0). In HeatHaze they are active only early/late; in Dust they disappear.
- **Crabs** are beach 3/4-fauna (ocean/lake-free, warm sand; excluded from marsh/alpine). A pre-rain cue (`forecast` sample has rain, current does not) ×1.35 for up to 60 s reads as "crabs are restless before a storm". This is a game cue, not a scientific claim (see Section 7.3).
- **Turtles** should also be temperature-gated in cold biomes (alpine/taiga: 0 below 5 °C).
- **Time-of-day modifiers** (multiply the table): fish dawn/dusk ×1.25, midday Clear ×0.85, night ×0.55; frog night/dawn ×1.3 and midday heat ×0.5; dragonfly daytime only; firefly uses `glow = night + 0.55*twilight` and the temperature/humidity rule in 3.3.

### 3.3 Fireflies

Current code (in `sky.rs::sync_fireflies`): `FIREFLY_POOL = 192`, `FIREFLY_CELL = 56`, `FIREFLY_DENSITY = 0.28`, `show = cfg.all_fx && cfg.fireflies && glow > 0.08`, where `glow = (night + twilight*0.55).clamp(0,1)`. Cells are hashed world positions; that is the right pattern. Extend it:

1. **Biome density** (authored range, not all 9 biomes alike):
   | Biome | Firefly density |
   |---|---|
   | GloamfenMarsh | 1.00 |
   | EmeraldMeadow | 0.75 |
   | Rainforest | 0.55 |
   | AutumnWoodland | 0.45 |
   | SunlitSavanna | 0.20 (warm/humid nights only) |
   | BorealTaiga | 0.10 (warm summer nights only) |
   | SnowyAlpine, SunbakedDesert, HighlandRock | 0.00 |
   - For hashed firefly cells, query `terrain.biome_at(cell_x, cell_y)` and open-water status, and cache per cell. Do not simply use the player's biome: a firefly cell across a marsh border should remain a marsh firefly. (Cells outside `all_fx` stay hidden.)
2. **Weather factor** from the activity matrix (or a closed form):
   ```rust
   let rain_off = (1.0 - 2.5 * weather.precip).clamp(0.0, 1.0);     // 0 by ~0.4 precip
   let wind_off = (1.0 - (weather.wind - 0.35).max(0.0) * 1.6).clamp(0.0, 1.0);
   let temp_on  = smoothstep(8.0, 14.0, weather.temp_c);            // most species need >10 °C
   let humid    = 0.65 + 0.35 * weather.wetness;                     // damp nights are better
   let factor   = rain_off * wind_off * temp_on * humid;
   let density  = 0.28 * biome_density * factor;                     // cell occupancy threshold
   ```
   `fog` factor ~0.4 in the table (they still glow through mist, dimly); `Drizzle` 0.15; `Rain`/storm/snow 0; `HeatHaze/Dust` 0; `Windy` 0.25.
3. **After-rain bonus**: if rain ended < 60 s ago and `precip < 0.05`, multiply by 1.2 (max density clip). "Damp, cool, not raining." Clear a few seconds after rain starts, and re-emerge within ~15–20 s after it stops — the `WeatherState` smoothing handles the re-emergence naturally.
4. **Marsh boost**: in GloamfenMarsh, a damp clear night multiplies density by 1.25 and increases glow `inten` by ~10–15% (the will-o'-wisp beat). Don't make fireflies brighter than HDR bloom thresholds everywhere; the pool is 192 sprites.
5. **Never make fireflies a follower**: all cell positions remain hashed world cells relative to the camera rect as now; only occupancy changes.
6. **No fireflies while `cfg.all_fx` or `cfg.fireflies` are off**, and keep `O` toggle. Weather gating should live in a helper (`weather::firefly_density(...)`) so tests can assert rain → 0.

### 3.4 Flora and prop reactions

Every prop is a shader quad with `FoliageMaterial`, and ground world-life (reeds, rocks) joins the same pipeline. Add a `Vec4` `weather_info = (wetness, snow, rain_flatten, wind_dir_angle)` to `FoliageUniforms` (at the end, to avoid reordering existing fields) and to `foliage_sway.wesl`. Because the sky/fx code already skips uniform updates for props outside the visible view, cost stays bounded.

| Prop / life | Wind | Rain | Snow | Notes |
|---|---|---|---|---|
| `Oak` | Existing sway × weather factor | Darken trunk/canopy ~12%; canopy intercepts rain (under-canopy wetness ×0.25); drips 20–40 s after rain | White cap on upper canopy pixels; snow-covered trees sway less | Canopy shelter detection for the explorer (optional now) |
| `AutumnOak` | Existing sway × factor; **Windy > 0.72 detaches leaves** | Dampens; leaves still fall slowly; puddles under canopy | First flakes stick on dark branches | Leaf-gale particles use the existing leaf frames, world cells |
| `Pine` | Stiff, already lower amp; wind streamers | Drips; less under-canopy rain | Snow caps on branch tiers; snow load slightly reduces sway | Taiga/Alpine snow silhouette |
| `SnowPine` | Stiff; snow load reduces sway | Drips | Snow caps + ground snow; warm sun slides clumps occasionally (rare world-cell puff) | |
| `Acacia` | Light, quick sway (existing) | Darken leaves | Never snows in `SunlitSavanna` | Flat crown gives shade for HeatHaze (gameplay later) |
| `JungleTree` | Small sway in normal wind; big in storms | Darkens; **strong under-canopy shelter**; big drips for 30–60 s after | — | Steam/mist cells after rain |
| `DeadTree` | Rigid; creak not implemented | Darken bark, slight sheen | Frost/snow on top edges | No shelter |
| `Cactus` | Rigid | Darkens/saturates; small drip glints | — | Rare rain bloom is a later nice-to-have |
| `Rock` | Rigid | Darken ~12% + wet sheen (legacy wet shader math); puddle at base | White top-pixel caps; rime on cold clear dawn | No sway |
| `Bush` | Sway × factor | Darken; light shelter | Snow cap | |
| `FlowerClump` | Sway; **petal emission in dry wind** | Stems flatten/bend; petals knocked off briefly | Buried/white tips | Petal colours from `BiomeDef::detail_a`/`detail_b` |
| `GrassTuft` | Existing wind field; stronger long-wave bending in Windy | **Flattening** (bend toward ground), darker green, sparkle after | Snow tips/white cover | Rain flatten also reduces sway amplitude |
| `Reeds` | Strong sway (marsh); height-scaled | Bend, seed heads droop; marsh mist around | Tips frost | Ground reeds share shader; world-life reed clumps follow |
| `Glowcap` | Rigid; pulse only | Wetness boosts glow 10–25%; drip glints | Dimmer under snow (light muffled) | Damp night signature; no extinguish |
| Lotus lily (world-life) | Tiny bob (not currently shader-driven) | Flatten/bob; rain rings in water | — | Bloom open/closed is a static tile today; dynamic variant later |
| World-life water rocks / shore stones | Rigid | Darken + wet sheen | Snow caps | Share prop shader |
| Beach finds (wrack) | Rigid | Darken; storm wrack line could shift later (static today) | — | |

**Implementation notes**
- Darkening is luminance-only: `rgb *= 1.0 - 0.14 * wetness` (bark slightly more); add specular/sheen only where the existing shader has a wet path. Snow blends toward `BiomeDef::ground[4]` / `[5]` by `snow_cover` and local slope/top-facing factor.
- A **shelter test** can be cheap in v1: query the same prop list used for shadows/light for tree canopies within a radius of the explorer and test whether the explorer's base point is inside a canopy footprint. `PropSprite` knows the prop kind/position; cache the result at 4 Hz. Later, add `ShelterZone` entities for buildings/caves. Under shelter: wetness/temperature exposure ×0.25, wind sway exposure ignored for HUD comfort, and rain particles still render globally (a canopy-mask for rain can be a later visual polish).
- Do not re-bake tiles or world-life textures for wetness/snow; drive it in shaders. Re-baking per tile would hitch and fight determinism.

### 3.5 Weather ambient: world/screen anchoring plan

| Effect | Anchoring | Implementation | Budget / notes |
|---|---|---|---|
| Rain streaks / snow / dust veil / heat shimmer | **Screen/view** (camera) | New full-view WESL weather overlay (or extension of atmosphere pass): hash columns/flakes in view space, slant by wind, masked by `precip`/`dust`, snow parallax; uses time, not explorer position | Shader; cost constant. Density scales with `precip`, quality tier, accessibility |
| Rain splash rings | **World cells** (24–32 px hashed) | Hashed cells in the camera's visible world rect; for each eligible cell spawn a short ring/drop sprite (pool) at ground screen row; scale by precip and slope; skip steep slopes, skip open water (use water shader rings) | ≤96 splash particles alive; deterministic |
| Water rain rings | Water shader | Hash rings in `world_water.wesl` view-space/world-space from `rain` uniform | No PDE impulses for individual drops |
| Falling leaves | **World cells** (48–64 px) + wind | 1–2 leaf sprites per cell in `AutumnOak` areas / Windy, drift downwind, fade after ~2 s | Use `FxAnim::Leaf`/`LeafTumble`; ≤64 alive |
| Petals / seed fluff | **World cells** | Meadow (`FlowerClump`) and Savanna (fluff) in wind; colours from biome `detail_a/b` | ≤48 alive |
| Snowflakes near-mid layer | **World cells / parallax** | Screen overlay for far layer + a few world-anchored flakes near the player plane for depth | Keeps walking through snow believable |
| Dust / sand streamers | **World cells**, lower third of view | Wind-aligned streaks around ground; stronger in DustStorm/HeatHaze wind | Use `FxAnim::StreakH*`/`Grit` |
| Mist / steam patches | **World shader + sparse cells** | Fog density in atmosphere pass; optional low mist sprites over water at dawn/after rain | No wall of fog over land |
| Fireflies | **World cells** (existing) | Occupancy × biome/weather factor | Keep pool 192; O toggle |
| Canopy drips | **World cells** | After rain, under-tree cells drip 1–2 `Drop` sprites every ~0.5 s for 20–60 s, using tree footprint positions from the prop query if available, else hashed cells in forest biomes | ≤32 alive |
| Lightning | **World/sky sprite** + sky uniform | 1–2 frame bolt at a hashed horizon point in the view; full-screen glow clamped; no attachment | Accessibility filter |
| Rainbow | **Sky/screen overlay** | Anti-solar arc, low sun, post-rain window, fade 30 s | Asset/shader effect (see 4.4) |

**Do not reuse `PlayerFxSim`'s ambient path for these.** Its ambient emission is tied to the player position (`emit_ambient` around the explorer) and the runtime intentionally disabled it. Either add a world-origin emitter API to the FX pool (with an explicit world position and no player coupling) or add a separate `WeatherFxPlugin` pool that reuses the same `FxAnim` atlas masks. Keep the existing player FX bursts for player-caused splashes.

### 3.6 Wetness, puddles and snow cover

Maintain two smoothed world-state values in `WeatherState` (v1: global/local around the player; later per render cell):

| Field | Source | Rise | Fall | Notes |
|---|---|---|---|---|
| `wetness` 0..1 | `precip` (unless under shelter) | 0.05/s at precip ≥ 0.6; 0.025/s at drizzle | Clear 0.006/s; Windy 0.010/s; Marsh floor 0.35 (humid); Desert 0.018/s; heat 0.012/s | Full wet in ~20 s of heavy rain, dry in ~2–3 min of sun; faster in wind |
| `snow_cover` 0..1 | snow precip when `temp_c < 0.5` | 0.035/s heavy, 0.015/s light | Melt: 0.012/s in sun above 4 °C, 0.020/s in rain above 2 °C, 0.004/s in shade/cold | Cap by biome: Taiga/Alpine/Highland 1.0; Meadow/Autumn/Marsh 0.5; Savanna/Desert/Rainforest 0.0 |
| `puddle` (derived) | `wetness > 0.55` on flat non-sand ground, slope from `terrain.sample_at` | follows wetness with offset | dries with wetness; longer in Marsh | Drainage/depression mask: use low slope + low-frequency noise; beach sand drains, rock flats hold shallow sheen |

- **Shading**: wetness darkens ground/terrain and props by 10–14% luminance, adds sheen/puddle sky reflection via the legacy `world_shader.wesl` puddle math ported to the open-world surface pass. Snow blends the ground toward lightest biome tones by `snow_cover`, not a flat white overlay; use slope (upward-facing) and canopy coverage to vary thickness.
- **Movement/gameplay (later)**: snow cover > 0.6 → speed ×0.94; > 0.9 → ×0.88. Wetness > 0.55 on land → footstep splash FX and slightly louder steps (audio later). No slip/damage.
- **Canopy interception**: under dense tree canopy, wetness accrues at ×0.25 and snow at ×0.35; after rain, canopy drips visually. This makes forests feel dry-ish and safe — a cozy refuge.
- **Fire**: expose `flammability = (1.0 - wetness).clamp(0, 1) * (1.0 - snow_cover)` in `WeatherSample`; fire spread and flame extinction consume it later. When a `Flame` exists, uncovered flame is extinguished after 3–8 s of `precip > 0.25`; sheltered (under roof/canopy) flames stay lit but flicker; relighting is manual after dry. Decide explicitly what counts as sheltered (canopy vs roof) — Minecraft's rain puts out fire blocks but not campfires (a known quirk/bug), and RimWorld explicitly extinguishes unroofed fire. Cozy rule: **rain never destroys anything; it only puts out uncovered flames and makes surfaces wet.**
- **No terrain rebuilds**: all of this is shader uniforms and overlay passes.
- **Water**: the water shader already mirrors the sky; adding `sky_wind` / swell scaling from weather and a rain-ring hash gives the whole water world a weather response without touching the PDE grid for each drop.

---

## 4. Day/night × weather coupling

### 4.1 Phase table

| Time window | Weather bias | Sky / light | Life cues |
|---|---|---|---|
| 00:00–04:30 deep night | Clear, cold, fog banks forming in marsh/valleys; snow; rare distant storm | Stars/moon max on Clear; overcast hides stars and raises ambient slightly (cloud glow), no moon disc; fireflies fade past midnight | Fish slow; frogs still call; no dragonflies |
| 04:30–07:00 dawn | **Radiation fog peak** in Marsh/Meadow/Taiga/Highland/coast; frost; clearing after rain → steam | Long low sun; fog glow; frost glints; rainbow possible only if rain is still ending with sun behind | Fireflies linger 30–60 s in marsh if clear; birdsong later; fish dawn feed ×1.25 |
| 07:00–10:00 morning | Mist burns off; Fair; Sunshowers in Rainforest/Meadow; sea fog lingers on coast | Bright, soft; cloud shadows start moving with wind | Dragonflies appear once temp ≥16; crabs active on beach |
| 10:00–14:00 midday | Heat builds; **HeatHaze** in desert/savanna; convective clouds build in Rainforest/Savanna/Marsh | Highest sun, shortest shadows; under HeatHaze, horizon shimmer; overcast dims by ~20–30% | Fish deep in clear midday; frogs shelter from heat; dragonflies active |
| 14:00–18:00 afternoon | **Thunderstorms peak** (especially Rainforest/Savanna/Marsh), downpours, snow squalls in alpine, dust storms, wind | Storm clouds obscure sun; rain/or dust dim light; rain shafts visible | Fish surface in rain; dragonflies gone in storms; crabs burrow |
| 18:00–21:00 dusk | Showers ending, sun breaks, **rainbows** with low sun; fog starting in marsh; fireflies emerge if no rain | Warm low light, long shadows, stars begin at late dusk | Fireflies on (if weather factor > 0); frogs chorus after rain; fish dusk feed |
| 21:00–24:00 night | Clear cold nights (stars, moon), overcast nights, snow, marsh fog, light rain; storms rare | Fireflies peak; aurora in Taiga/Alpine clear cold nights; moon/star visibility from weather | Fireflies peak; frogs call; fish slow |

### 4.2 Sky/light uniforms from weather

| Quantity | Current source | With weather |
|---|---|---|
| `SkyState.cloud_coverage` | default 0.53, static (only user controls not present except shader cloud visibility mode) | Set each frame from `WeatherState.cloud`, smoothed; compose with debug overrides. Weather's target = kind cloud + small front variation; never jump |
| `SkyState.cloud_wind` | `(7.0, 2.5)` | `wind_dir * (4 + 9*wind)`, smoothed; reused by cloud-shadow map and water reflections |
| Stars | `sky_pass.wesl`: `star_vis = night*1.15 + tw*0.22` | `star_vis *= (1 - 0.92*cloud) * (1 - 0.75*precip) * (1 - 0.8*dust)`; stars hide under overcast; the Milky Way dims harder |
| Moon | `SkyState::moon_visibility()` geometric | Multiply by `(1 - 0.9*cloud) * (1 - 0.65*precip)`; overcast hides the disc (ambient lift instead); clear cold night keeps it crisp |
| Night tint | `night_tint.wesl` alpha = `night*0.60 + twilight*0.10` | Keep, but under heavy overcast add a small neutral lift (+0.08 max) and reduce twilight warmth; under clear night keep deep blue |
| Day light | `SkyState::light_strength`/day factor | Multiply direct light by `(1 - 0.35*rain) * (1 - 0.25*overcast) * (1 - 0.7*dust)`; no hue shift; storm dimming should feel like cloud cover, not night |
| Fog | none | Add `fog` uniform to the atmosphere pass; fog density = `state.fog × biome gain`; world-positioned low-frequency patches; thicker near water/low ground; no flat white screen |
| Heat shimmer | none | Screen-space distortion limited to horizon band during HeatHaze (subtle, motion-settable off) |
| Fireflies | `glow = night + tw*0.55` | × weather/biome factor (3.3) |
| Lightning | none | See 2.9 + 6 |
| Cloud shadows | cloud map coverage | Already follows `SkyState.cloud_coverage`/wind; smoothing weather means soft transitions; `J` stays a user override |

### 4.3 Fog specifics

- **Radiation fog** (NWS): clear skies, calm/light wind, saturated soil, low dewpoint depression → dawn marsh/meadow/valley/lake. Implement via the fog weight multiplier (2.6) and the wetness floor; it should look patchy over water and low ground, burning off from the top.
- **Advection / sea fog** (NWS, Met Office): warm moist air over cooler water → coastal fog at dawn/morning, any season; no Clear-night prerequisite. Use `coast` proximity + dawn + temp differential as trigger; keep fog out over open land.
- **Orographic cloud cap / ice fog** in Highland/Alpine: fog increases with elevation; snow squall sets fog 0.65. Fog affects light and HUD visibility but **not gameplay** in v1 (no stealth).
- Fog rendering should sample a world-space drifting noise so patches move with wind; do not use a uniform alpha full-screen sheet that follows the camera exactly (it will read as a filter).

### 4.4 Rainbows

- Physics: rainbow centred on the antisolar point, ~42° radius; needs low sun behind the observer and rain in front. In game terms: trigger when `Rain`/`Downpour`/`Sunshower` ends (or is ending) with `sun_dir.y` between ~0.05 and 0.35, `cloud` 0.25–0.65, and sun not blocked by storm darkness. Morning rainbow opposite the sun (west), evening rainbow (east); orient the arc in the sky/screen plane accordingly.
- Visual: a subtle pixel-art arc overlay in the sky band (or a world-space arc north of the camera when the sun is low), 2–3 band palette, fade in 5 s / hold 20 s / fade out 10 s. Don't show it during rain when clouds are too heavy. Optional rain-shaft glints.
- A **double rainbow** is a rare extra (5% of rainbows); don't spend time on it now.
- Tie-in: rainbows only after weather clears, making "waiting out the rain" rewarding. Also add a small post-rain wet-grass sparkle.

---

## 5. Gameplay hooks: now vs. later

Priority lens: an early cozy RPG with exploration, movement, swimming/wading, jumping, climbing slopes and no combat/fire system yet.

### 5.1 Implement now (shippable in weather v1)

| Hook | Why now | Rule / numbers | Touchpoints |
|---|---|---|---|
| Weather core + biome profiles | Foundation for everything | Equal to Section 2 | New `smooth_terrain/weather.rs`; init in `SmoothTerrainPlugin`; schedule after `SmoothSet::Input`, before `Sky` systems |
| Local weather field + smoothing | Guarantees local, authored feel and no popping | `u` fbm + wheel + smoothing constants (2.3, 2.10) | Pure functions + `WeatherState` resource; unit tests |
| Couple to sky / clouds / wind / fog / light | Makes weather visible without new assets | Section 4.2 | Write cloud coverage/wind targets into `SkyState` from `WeatherState` before `sync_sky_pass`; add weather uniforms to sky/atmosphere shaders |
| World/screen-anchored precipitation + splashes | Core weather feel; respects no-follower rule | Section 3.5 | `WeatherOverlay` shader or atmosphere pass; world-cell splash pool |
| Wetness + puddles + snow cover visuals | Rain must "land"; ties weather to terrain identity | Section 3.6; port `world_shader.wesl` puddle/wet math; snow toward `ground[4..5]` | `FoliageMaterial` + surface pass; no tile rebuild |
| Firefly weather + biome gating | Cheapest high-delight ecology link | Section 3.3 | `sync_fireflies` |
| Fauna activity factors + shelter | Makes fish/frogs/dragonflies/crabs react without new entities | Section 3.1/3.2; 0 = hide/burrow/dive, not despawn | `water_live.rs`; activity smoothing per actor |
| Wind drives existing foliage sway + leaf/petal cells | Reuses existing `foliage_sway.wesl`; immediate "living world" feel | `sway_wind` formula (2.10); AutumnOak leaves in Windy, petals in Meadow, fluff in Savanna | `shader_fx.rs::sync_foliage` (or equivalent), wind uniforms; world-cell emitter |
| Footstep puddle splashes | Player-caused, allowed, cheap, tactile | When `wetness > 0.55` and on land, walk/run step emits 2–4 `Drop`/`Ring` frames at feet; none on dry sand/snow; reuse FX pool | `fx.rs` events + weather query |
| Canopy shelter (explorer) | Cozy, mechanical, uses existing trees | Under any tree canopy: wetness accrual ×0.25, HUD "Sheltered"; no movement effect | Cache at 4 Hz via prop query; later `ShelterZone` |
| HUD weather badge | Readability/accessibility foundation | Section 6 | `runtime.rs` HUD; separate widget entity rather than extending dev text |
| Accessibility settings | Must be present before lightning/motion-heavy weather ships | Section 6; default gentle; no follower particles | `WeatherConfig` resource + keys/settings |
| Weather test hooks | Determinism + screenshot harness | `TERRAIN_WEATHER=<kind>` env, debug cycle key maybe; no effect on normal play | `dev_screenshot` harness extension |

### 5.2 Later hooks (clean extension points; do not build yet)

| Hook | Why later | Prepared API / design |
|---|---|---|
| Rain extinguishes uncovered torches/campfires | No fire/torch props in the open world; `bonfire` uniform parked; legacy water scenes only have a lantern sprite | Add `Flame { lit, sheltered }` + `WeatherSample::flammability`; uncovered flames die after 3–8 s of `precip > .25`; relight manually after dry. Do **not** extinguish glowcaps |
| Wetness reduces fire spread | No fire simulation exists | `flammability = (1-wetness)*(1-snow_cover)`; integrate when fire grid exists; rain-soaked grass ignition chance ↓; RimWorld-style "rain stops unroofed spread" |
| Wind drift on arrows/projectiles | No combat/projectiles yet | `projectile_accel = wind_dir * wind * K_DRIFT` (≈10–18 px/s² at gale for a visible but fair nudge; scale by projectile mass); only when wind > 0.55; debug gizmo/test |
| Snow slows movement | v1 can ship visuals without a speed change; speed change needs tuning | `speed_mult = 1 - 0.06 * smoothstep(0.5, 1.0, snow_cover)`; never more than 12%; no slip; works with slopes/swim excluded |
| Temperature / hypothermia / warmth | Needs fire/shelter/food systems to be cozy rather than punishing | `Comfort { Dry, Chilly, Cozy, Overheated }`: e.g. Chilly when wetness > .5 and temp < 8 °C → −10% stamina regen or −5% speed; cancelled by dry clothes? (not in game), sunlight, shelter, warm fire/food later. **No health loss.** HUD advisory icon only. Desert midday heat: shade/water proximity reduces; "Overheated" mild. Cozy bias: more buffs for comfort than penalties for discomfort |
| Seasons / multi-day phase | Current header lacks a calendar/day count | Add `SkyState.day`; 4 seasons × 8 days (or 8-day wets/dry). Per biome season weight tables: Savanna wet/dry, Autumn leaf peak, SnowyAlpine permanent winter, Meadow bloom days, Rainforest wetter. Also modulate temperature mean. Use to turn Savanna dry-phase weights into wet-phase weights |
| Weather forecast / barometer | Adds UI and a reason, but Stardew/BotW show it's valuable | Diegetic item later (weather stone / hanging moss / barometer) + 2-slot HUD forecast icon; `WeatherField` already supports sampling the future |
| Weather-driven fishing / rare creatures | Needs a fishing loop | Fish bite tables by weather (rain surface), rare visitor cells keyed by weather epoch; never follower |
| Weather-driven NPC schedules / quests / dialogue | No NPC/dialogue system | "Shelter from the rain" zones, indoor schedules, "catch X during rain" quests; use `WeatherState` queries |
| Crops / plants watered by rain | No farming/plants growth loop (static props only) | Rain auto-watering, growth modifiers (Stardew model); puddle/soil wetness |
| Weather audio | No audio system exists | Hooks: rain loop intensity, wind bed, delayed thunder, drip after rain, muffled snow; captions |
| Lightning gameplay (strikes, charged glowcaps, etc.) | Risk to cozy tone; accessibility first | Keep cosmetic; optional "lightning makes glowcaps pulse" non-damage event. No strikes on player/structures by default |
| Caves/overhang shelter, roofs | Need building/cave system; cliffs have cave visuals only | `ShelterZone` component/query; dry under overhang; rain not drawn indoors (later) |
| Wet ground → richer trail markings | Nice polish | Footprint decals on wet ground/snow (world-anchored); snow footprints; tie to `FootSide` events; cap decals |

### 5.3 Hooks to explicitly *not* do in v1

- No global weather roll (e.g., a single `rand::gen()` per day for the whole world) — it would flatten biome identity and contradict the regional field.
- No weather-driven despawn of deterministic animals, no mass spawning in storms, no followers.
- No damage or death from lightning/cold; no lightning-caused fires; no slippery climbing (BotW's rain-slip is famous but anti-cozy for a traversal sandbox without climbing gear).
- No weather that requires re-baking terrain tiles or world-life textures every frame.
- No per-drop water PDE impulses; no giant ground-wetness grid at tile resolution in v1.

---

## 6. HUD, readability and accessibility

### 6.1 Minimal weather + time display

Current HUD is a developer text block (`update_hud`, `HudRoot`, Text). Reading `Time HH:MM · mood · Cycle ON/OFF` already exists. Recommended **weather badge** (separate, compact, not appended to dev text):

```
┌──────────────────────────────┐
│  [icon 16×16] 12°C  Drizzle  │    ← default pill, dark 70% backing plate, light text
│  (hover/focus: Wind 3 m/s NW · Feels 10°C) │
└──────────────────────────────┘
```

- **Show at all times** (unless H key hides HUD): icon + temperature + one-word label.
- **Time** stays the existing clock; combine visually only if desired: `[sun/moon icon] 14:20 · 12°C · Drizzle`. Do not duplicate. Keep cycle state in the dev/options layer, not the default pill.
- **Wind** only appears when `wind ≥ 0.45` (breeze) as a small chevron/arrow + word on hover or as a third token ("Breeze") — otherwise it is noise. Wind direction arrow rotates by `wind_dir`; no numeric m/s in the default pill.
- **Labels** (short, translated in user language): Clear, Fair, Overcast, Mist (Fog at dawn/dawn marsh) / Fog, Drizzle, Rain, Downpour, Thunderstorm, Snow, Snow squall, Windy, Heat haze, Dust storm, Sunshower. In Rain/Snow when `phase == Sleet`, label "Sleet".
- **Icons**: 16×16 hand-authored 1-bit + 2 accent-color sprites matching the game's ink-outline pixel art. Suggested glyphs: sun; sun+small cloud; cloud; cloud+1 drop; cloud+2 drops; cloud+3 drops; cloud+bolt; cloud+snowflake; cloud+wind+snow; wind swirl; sun+heat waves; dust spiral; sun+drop (sunshower). Never color-only; icon shape + text label.
- **Transitions**: fade the icon/label over 0.3 s when the kind changes; temperature rolls to the new integer over 1 s; no flashing. Forecast (if added later) is a small `→ [next icon]` token only when a forecast mechanic exists.
- **HUD placement**: avoid covering the terrain horizon/fog band; use a corner with safe-area padding and scale with HUD scale setting. Contrast: badge plate guarantees ≥4.5:1 for text over any sky/fog; white text with dark outline is not sufficient at 12 px without a plate.
- **Dev HUD**: keep the current debug lines; add `FX: weather <label>` and `weather target/kind` only in the dev line if useful.

### 6.2 Accessibility & comfort settings

| Setting | Options | Default | Effect |
|---|---|---|---|
| Weather effects | Full / Reduced / Off | Full | Full: all. Reduced: precipitation density ×0.4, no lightning flash (a soft sky brighten + distant thunder caption instead), snow/leaf count ×0.5, heat shimmer off. Off: no precipitation particles, no leaves/dust, no lightning, no heat shimmer, no sound cues; **gameplay/gating/temperature still works** |
| Lightning | Full / Gentle / Off | **Gentle** | Gentle: bolt sprite visible, screen-glow amplitude ≤ 25% of Full, max one flash per 5 s. Full: still hard-capped and never full-screen white. Off: no flash; optional distant rumble caption |
| Screen shake | On / Off | Off | Weather adds no camera shake in v1; if ever added, off by default and never on lightning |
| Motion / sway | follows existing `Q` sway mode + `Z` all-FX | As existing | Wind still affects gameplay wind values if player turns visuals off |
| Rain audio / thunder audio | Sliders (when audio exists) | Moderate | Rights independent sliders; thunder never louder than ambient peak; caption `[distant thunder]` |
| Temperature unit | °C / °F | °C | Display only |
| HUD scale / high contrast | Existing UI scale + new plate contrast | Current | Plate alpha 0.72 dark neutral; text light; support larger font |
| Captions (later) | On / Off | On | Rain, thunder, wind gusts, drips for deaf/hard-of-hearing players |

**Photosensitivity (hard rules, non-negotiable):**
- No more than **3 flashes in any 1 second** (WCAG 2.3.1 level A) — we target **≤1 flash per 3 s** for lightning; user-configurable lower.
- No full-screen white flash. Flash is a brief localized bolt sprite + capped sky brighten. Keep luminance change area/intensity well below the general flash threshold; no red flashes.
- Avoid strobing from: rapid cloud shadow flicker, fireflies (current pulse ≈ 0.5 Hz is fine), rapid water glints, HUD icon changes. Cloud coverage/wind are smoothed; firefly pulses keep their current slow sine.
- `prefers-reduced-motion` equivalent: Bevy desktop has no standard media query; expose it as an in-game setting and read an env/config flag if the platform provides one. Honor existing `Z` (all FX) and `Q` (sway) toggles; weather-reduced mode should be a single clear option, not hidden behind multiple keys.
- **Do not encode critical information only in motion/color**: weather label + icon; wind label; temperature text; "Sheltered" label. Cloud darkening is never the only cue that rain is coming — HUD label changes before/with first drops.
- Optional "calm weather" toggle that suppresses storms entirely (Clear/Fair/Overcast only) for players who want pure cozy; this is also an accessibility option. Frame it in options, not cheats.

### 6.3 Readability rules of thumb

- Weather visual effects should never hide the player's feet or collision outlines: rain overlay sits above world sprites but below HUD and the player is never occluded by opaque fog; fog alpha caps around 0.55 at the player's screen region (whiteout only in Alpine SnowSquall, and even then leave ~20% visibility around the player); splashes stay low-alpha/1-frame.
- One weather change at a time; avoid stacking DustStorm + Thunderstorm + night. Wheel excludes nonsense combos (Desert never gets Snow; Alpine never gets DustStorm/HeatHaze; SnowSquall only in cold biomes).
- Prefer luminance shifts over hue shifts; keep biome palette intact.

---

## 7. Precedent

### 7.1 Games — how they bias weather by region/biome and gate play

| Game | How weather is biased | Spawn / gameplay gating | What to borrow / avoid |
|---|---|---|---|
| **Minecraft** | Weather is global and temporary, but precipitation **type** depends on biome temperature and altitude: cold/high biomes get snow instead of rain; rain is excluded from deserts, savannas, badlands ([Weather](https://minecraft.wiki/w/Weather), [Rain](https://minecraft.wiki/w/Rain)). | Rain dims daylight (light level 12), fills cauldrons, extinguishes fire blocks ([Cauldron](https://minecraft.wiki/w/Cauldron), [Fire](https://minecraft.wiki/w/Fire)); notably, rain does **not** extinguish campfires ([Campfire](https://minecraft.wiki/w/Campfire), [Mojira MC-141920](https://bugs.mojang.com/browse/MC-141920)) — a quirky exception worth deliberately deciding in our shelter rules. | Borrow temperature phase conversion + gameplay interaction with wetness/fire. Avoid a single global weather state for every biome; our local field is better for an exploration game. |
| **Stardew Valley** | Daily weather changes with the season; weather for tomorrow is on the TV forecast. Rain/storm appear spring–fall (rain totem in winter); wind only in spring/fall; winter snow; storms can hit crops and lightning rods ([Stardew Wiki Weather](https://stardewvalleywiki.com/Weather), [GameGeeks weather](https://gamegeeks.net/games/stardew-valley/wiki/weather), [Game Rant weather guide](https://gamerant.com/stardew-valley-weather-guide)). | Rain auto-waters crops, changes fish bites and villager schedules; storms bring lightning strikes; windy days are mostly aesthetic and carry spring petals/fall leaves ([Stardew weather guide](https://stardewvalley.run-digital.com/en/weather), [Game Geeks](https://gamegeeks.net/games/stardew-valley/wiki/weather)). | Borrow the forecast as an authored rhythm and weather-specific fish/bites; wind days as petals/leaves; seasons changing precipitation. Avoid crop destruction from lightning for cozy (our lightning is cosmetic). |
| **Breath of the Wild / Tears of the Kingdom** | Each area has its own weather cycle and forecast; community counts ~20 climate zones with per-zone cycles and temperature ([Zelda Wiki Weather](https://zelda.fandom.com/wiki/Weather), [stats video](https://youtube.com/watch?v=KVpClHn4hw8), [Zelda Dungeon/GameWith guide](https://gamewith.net/zelda-botw/article/show/38818)). | Rain: fire goes out, bomb arrows fail, climbing becomes slippery, thunderstorm makes metal gear attract lightning, weather affects electric effectiveness and stealth ([GameWith](https://gamewith.net/zelda-botw/article/show/38818), [GameSpot survival guide](https://gamespot.com/gallery/how-to-survive-every-environment-in-zelda-breath-o/2900-1150)). | Borrow regional weather cycles, clear mechanical rules and temperature zones; our temperature/weather readings echo the HUD forecast idea. Avoid punishing slippery traversal and lethal lightning in a cozy sandbox; keep rules legible and gentle. |
| **Skyrim** | Regions carry ambient weather information; the weather system draws from Clear/Cloudy/Foggy/Overcast/Rain/Thunder/Snow-type records ([UESP REGN](https://en.uesp.net/wiki/Skyrim_Mod:Mod_File_Format/REGN), [STEP Weather Reference](https://stepmodifications.org/wiki/SkyrimSE:Weather_Reference)). Survival Mode adds a **Cold** rating: increasing cold causes health penalties, slower movement, reduced lockpicking/pickpocketing, with warmth from fire, shelter, soups and warm gear ([UESP Cold](https://en.uesp.net/wiki/Skyrim:Cold), [Bethesda Survival Mode](https://elderscrolls.bethesda.net/en-US/news/skyrim-survival-mode-coming-soon)). | Cold scales in stages; warmth sources matter; weather is partly narrative even in base game ([TheGamer](https://thegamer.com/the-elder-scrolls-v-skyrim-survival-mode-guide)). | Borrow per-region weather chance tables. Treat cold as an optional, staged comfort system; base game's "weather as mood" shows it can be primarily atmospheric. Avoid health penalties by default. |
| **Valheim** | Each biome has its own weighted list of weathers; every 11 min 6 s the weather is re-rolled for the biome you are in; wet weather applies Wet, cold/freezing requires warm gear or fire ([ValheimDB Weather](https://valheimdb.com/weather), [MaxDPS status effects](https://maxdps.com/valheim/status-effects)). | Wet lowers health and stamina regeneration; cold/freezing in the Mountains and Deep North; shelter/fires/warm gear negate it; wind matters for sailing ([MaxDPS](https://maxdps.com/valheim/status-effects), [ValheimDB](https://valheimdb.com/weather)). | Borrow biome-specific weighted weather lists + wet/cold status + timed rolls. Our smoothing/blending is a refinement; keep the "wet is a state you can escape" idea as cozy comfort rather than regen tax. |
| **Red Dead Redemption 2** | Weather is driven by a time-and-location cycle; weather types only occur in certain areas — e.g. dust storms only in New Austin, snow showers only in Grizzlies West ([Red Dead Wiki](https://reddead.fandom.com/wiki/Weather_in_Redemption_2)). | Weather influences visibility, animal behavior and tracking (community/guide claims; treat as flavor, not precise spec). | Borrow landmark regional identity: a place should be remembered by its weather. Dust storms in the desert and snow in the mountains are strong mnemonic anchors. |
| **Animal Crossing: New Horizons** | Weather changes hourly and gradually, reflecting the season/hemisphere; snow replaces rain in winter (roughly Dec 11–Feb 24 in the Northern Hemisphere) ([GameWith Weather & Seasons](https://gamewith.net/animal-crossing-new-horizons/article/show/16343), [Nookipedia Weather](https://nookipedia.com/wiki/Weather)). | Rain waters flowers, so no watering needed; the Coelacanth appears only in rain; snow functions like rain for flora ([GameWith](https://gamewith.net/animal-crossing-new-horizons/article/show/16343), [Sportskeeda on snow](https://sportskeeda.com/esports/does-snow-count-rain-animal-crossing-new-horizons)). | Borrow gradual hourly transitions, seasonal precipitation phase, and calm utility (rain saves chores). Avoid the real-time wall-clock fuss for a 5-minute in-game day. |
| **RimWorld** | Weather events depend on biome and time of year; weather modifies wind speed; flashstorms are localized intense lightning storms ([RimWorld Wiki Environment](https://rimworldwiki.com/wiki/Environment), [Weather controller](https://rimworldwiki.com/wiki/Weather_controller), [event examples](https://rimworldwiki.com/wiki/Heat_wave)). | **Rain stops the spread of unroofed fires and eventually extinguishes them**; extremely large fires force a rain event ([RimWorld Wiki Fire](https://rimworldwiki.com/wiki/Fire)). | Borrow wetness/roofing as a fire rule and weather as a world system; avoid dry thunderstorms that ignite everything continuously (the wiki explicitly excludes them for that reason). |

**Common thread:** successful games make weather *(a)* region/biome-specific, *(b)* legible in simple rules ("rain puts out fire", "rain waters crops", "wet + cold = cold"), and *(c)* tied to a small number of creatures/resources/UI. None of them makes weather an unreadable simulation. Our closest living models are Valheim (per-biome weighted weather) + BotW (per-area cycles and clear rules) + Stardew (daily authored calendar and forecast), distilled into a cozy, non-punitive system.

### 7.2 Real-world climatology behind the palettes

| Fact | Design use | Source |
|---|---|---|
| Biome distributions track temperature and precipitation; Whittaker-style climate boxes are a standard way to partition biomes | The engine's 9-biome classification already does this; weather should layer on top of the same variables | [UMN Terrestrial Biomes](https://open.lib.umn.edu/environmentalbiology/chapter/terrestrial-biomes), [Beigaitė et al. 2022](https://pmc.ncbi.nlm.nih.gov/articles/PMC9302987) |
| Temperate deciduous forest: four seasons, 750–1500 mm rain/year; autumn color/abscission cued by shortening days and cooling; wind/rain finish leaf drop | Autumn Woodland: leaf-gale, cool fog, crisp starry nights, first snow; Meadow: mild rain/sunshowers | [NASA temperate deciduous forest](https://science.nasa.gov/kids/earth/mission-biomes/biotemperate), [Illinois Extension autumn color](https://extension.illinois.edu/blogs/good-growing/2019-10-08-why-do-tree-leaves-change-color-autumn), [UNH Extension fall foliage](https://extension.unh.edu/blog/2020/09/learn-science-behind-fall-foliage) |
| Boreal taiga mean annual temperature ≈ −5…+5 °C; long snowy winters, short summers | Taiga: snow-dominant palette, warm-spell conversion to drizzle/rain, aurora clear cold nights | [Wikipedia Taiga](https://en.wikipedia.org/wiki/Taiga) |
| Tropical rainforest climate: hot/humid all year, consistently heavy rainfall; many places have afternoon convective storms; Amazon has distinct wet/dry seasons | Rainforest: frequent rain/downpours, afternoon thunder, small diurnal range, steam/frogs/fireflies after rain | [Britannica wet equatorial climate](https://britannica.com/science/wet-equatorial-climate), [Geography Worlds Af climate](https://geographyworlds.com/blog/tropical-rainforest-climate-guide), [Tellus B review](https://b.tellusjournals.se/articles/10.16993/tellusb.34) |
| Savanna: 20–30 °C, 6–8 month wet season and 4–6 month dry season; dry-season onset brings violent thunderstorms and strong winds | Savanna: wet-phase storm/downpour weights vs dry-phase heat/dust; "first rains" moment; dust devils | [KDE Santa Barbara savanna](https://kids.nceas.ucsb.edu/biomes/savanna.html), [ASU Ask a Biologist savanna](https://askabiologist.asu.edu/anatomy-savanna) |
| Deserts have large diurnal temperature swings and occasional downpours/flash floods; haboobs are thunderstorm-outflow dust walls (up to ~70 km/h, hours long) | Desert: hot days/cold nights, HeatHaze, rare rain, DustStorm with a wind ramp and temperature drop | [Wikipedia Desert](https://en.wikipedia.org/wiki/Desert), [Wikipedia Haboob](https://en.wikipedia.org/wiki/Haboob) |
| Marsh/wetland will-o'-the-wisp lore involves methane/phosphine chemistry in wet organic soil; reflect as glowcap/firefly bloom rather than realism | Marsh: fog + bioluminescence signature (keep as fantasy, not a chemistry claim) | [Scientific American](https://scientificamerican.com/article/marsh-will-o-the-wisps-sparked-by-strange-chemistry) |
| Radiation fog needs clear skies, light wind, saturated soil and low dewpoint depression; advection/sea fog forms when warm moist air moves over cooler water | Dawn fog after clear damp nights in marsh/valleys; coastal fog independent of clear-sky requirement | [NWS fog tutorial](https://weather.gov/lmk/fog_tutorial), [NWS fog ingredients](https://weather.gov/source/zhu/ZHU_Training_Page/fog_stuff/forecasting_fog/RADIATION_ADVECTION_FOG.html), [NWS fog over water](https://weather.gov/safety/fog-water), [Met Office coastal fog](https://dev.weather.metoffice.gov.uk/learn-about-weather/types-of-weather/fog/coastal-fog) |
| Thunderstorms over land most commonly peak in mid-afternoon because solar heating destabilizes the lower atmosphere | Afternoon Thunderstorm/Downpour weights in warm biomes; rare night storms | [Britannica](https://britannica.com/science/Why-is-lightning-most-common-during-the-mid-afternoon-over-land) |
| Snow squalls are short, intense bursts of snow with strong gusty wind, sometimes lightning | SnowSquall as a short whiteout event in Snowy Alpine/Highland/Taiga | [OpenSnow snow squall](https://opensnow.com/news/post/snow-squall-explained), [NOAA snow squall study](https://repository.library.noaa.gov/view/noaa/69419/noaa_69419_DS1.pdf) |
| A rainbow is centred on the antisolar point (~42° radius), needs water drops and low sun behind the observer; morning rainbows are in the west, evening in the east | Rainbow trigger window (low sun, post-rain) and orientation | [Wikipedia Rainbow](https://en.wikipedia.org/wiki/Rainbow), [Wikipedia Antisolar point](https://en.wikipedia.org/wiki/Antisolar_point) |
| Petrichor is the earthy smell after rain on dry ground (plant oils/geosmin + ozone) | "First rains" desert/savanna scent callback (audio-less v1: wet-ground visual + later smell-like flavor text/audio) | [BBC](https://bbc.com/news/science-environment-44904298), [Wikipedia Petrichor](https://en.wikipedia.org/wiki/Petrichor) |

### 7.3 Animal-behavior evidence (honest confidence)

| Behavior | What the evidence says | Design decision | Source |
|---|---|---|---|
| Fireflies | Warm, humid evenings with little wind are best (air temps in the upper 70s–80s °F in the cited region); activity starts around dusk and lasts a few dark hours; rain/wind suppress flight. Activity varies by species and temperature | Clear→diminishing factors in rain/wind/cold; humid clear nights best; do not claim exact thresholds | [Farmers' Almanac](https://farmersalmanac.com/fireflies-weather), [Project Insect](https://projectinsect.com/when-do-fireflies-come-out-time-season-and-weather), [WJLA](https://wjla.com/weather/7weather-blog/firefly-forecast-dc-maryland-virginia-lightning-bugs-science-weather-prediction-underground-beetles-warm-humid-light-display-glow-leaves-food-shelter-habitat-nature-animal-insect) |
| Frogs after rain | Explosive breeding after heavy storm rain in eastern spadefoots; treefrogs call after showers | Strong post-rain activity boost, shelter during rain — well-supported and reads great | [UF/IFAS](https://edis.ifas.ufl.edu/publication/UW474), [Virginia DWR](https://dwr.virginia.gov/blog/frog-friday-squirrel-treefrog) |
| Fish vs. barometric pressure/rain | Evidence is **mixed/limited**: one yellow-perch study; some work links fish feeding to weather/barometric variation; "fish bite in rain" is partly angler lore | Use as a soft activity cue (fish surface more in drizzle/rain, deep in storms), not a simulation rule; no player-facing promise | [Bemidji State study](https://pines.bemidjistate.edu/j-earth-life-sci/50/), [Taylor & Francis abstract](https://doi.org/10.1080/02705060.2012.666927) |
| Crabs before storms | Rain changes salinity/temperature/pressure and can shift crab movement; "crabs sense a storm coming" is largely folklore/angler observation | Use the pre-rain restlessness as a *game cue*, not science; label it as such in code comments | [Foragefish](https://foragefish.org/does-rain-affect-crabbing) (angling/community source, low confidence) |
| Fireflies after rain | Indirect: humidity is favorable, rain itself suppresses flight; re-emergence when rain stops | Re-emerge within ~15–20 s, small post-rain bonus | as above |

Evidence note: this brief was assembled from web search snippets and pages that were reachable at the time; some primary pages (game wikis/science sites) returned 403/SSRF errors, so several game details rest on search-result excerpts and secondary guides. Treat numeric game specifics as "how it works per the cited community source", not as code-verified fact. The local code facts are read directly from the repository.

---

## 8. Implementation plan (suggested PR slices)

### M0 — Weather core (pure logic + resource; no visuals)

- Extend the existing `src/weather.rs` core (or add a thin sibling Bevy module if it changes):
  - `WeatherKind`, `PrecipPhase`, `WeatherSample`, `WeatherTarget`
  - `BiomeWeatherProfile` and `biome_weather_profile(Biome)` with the 9 × 14 weight table, hour multipliers, temperature conversion, phase rules.
  - `WeatherField::sample(terrain, x, y, clock)` pure function. Use a `WeatherClock { total_hours, time_of_day, day }` derived from `SkyState`.
  - `WeatherState` resource: target, smoothed sample, `kind`, `kind_held_secs`, `wetness`, `snow_cover`, `lightning_clock`, `rain_ended_at`, optional `forecast`.
  - Systems: `update_weather_target` at 4 Hz; `smooth_weather` each frame; run `.in_set(SmoothSet::Sync)` (after `SmoothSet::Input` advances `SkyState`, before the sky plugin's systems that run `.after(SmoothSet::Sync)`). When `!sky.auto_cycle`, freeze targets/clock.
- Add `day: u32` to `SkyState` (increment on wrap in `advance`), plus `hour_of_day()`/`total_hours()` helpers. Note: `[`/`]` scrubbing jumps time; weather re-samples instantly (fine for debug).
- Optional debug: `TERRAIN_WEATHER=<Kind>` env or a hidden dev cycle key; add weather label to `cfg.hud_summary` or dev-only line. The screenshot harness `TERRAIN_SHOT_*` should gain `TERRAIN_SHOT_WEATHER` and pin the weather clock for deterministic captures.
- Unit tests:
  - Each biome's weights sum to 100.
  - Cold temps convert rain→snow, warm temps convert snow→rain; no snow in Rainforest/Desert; no HeatHaze at night.
  - Sampling is deterministic for `(seed, x, y, time)` and different across far-apart positions; same `u` drifts with wind.
  - Smoothing time constants produce no jumps; pause holds weather.
  - Firefly factor = 0 in Rain/Downpour; frog post-rain multiplier > 1 for 2 h; activity matrix values bounded.

### M1 — Sky, wind, HUD

- Weather system writes smoothed `cloud_coverage`/`cloud_wind` targets into `SkyState` (running after `SmoothSet::Input` advances the clock, before the sky plugin's systems that run `.after(SmoothSet::Sync)`); `sync_sky_pass` then reads them unchanged. Expose `weather` uniforms to `sky_pass.wesl` for star/moon occlusion, fog, lightning glow (if lightning is in the same slice) and dimming.
- Extend `SkyState` or `TerrainSky` to avoid double sources of truth: `WeatherState` owns targets; `SkyState.cloud_coverage`/`cloud_wind` remain what sky systems read.
- Weather badge UI in `runtime.rs` (spawn/update, input prompt guard so seed prompt doesn't swallow anything; H hides it with HUD).
- Tests: headless — weather badge text updates for a forced sample; cloud coverage follows target and settles within expected bounds; pause freezes; user time scrub changes weather sample deterministically.

### M2 — Precipitation, wetness, snow, world FX

- `WeatherOverlay` WESL pass (rain/snow/dust/heat shimmer) + new shader file registration; or extend atmosphere pass if uniform space permits. Keep additive/multiply passes neutral-luminance.
- Add `weather_info: Vec4` to `FoliageUniforms` + `foliage_sway.wesl`: wet darken, snow cap/blend, rain flatten for GrassTuft/FlowerClump/Reeds, wind direction (optional). Update in the existing per-prop uniform sync only for visible props.
- Open-world surface wetness/puddle pass: port wet/puddle sky-reflection math from `src/world_shader.wesl`; add `wetness`, `snow`, `fog` uniforms to the terrain surface/atmosphere passes. No tile re-bakes.
- `weather_fx.rs`: world-cell emitters (splashes, leaves, petals, snow-near, dust, canopy drips) reusing `FxAnim` atlas frames or dedicated sprites; cap counts. Do **not** extend `PlayerFxSim` ambient follower logic.
- Water: drive `WaterUniforms.ambient_and_grid.x` / `sky_wind` from weather; add rain-ring hash uniform/overlay in `world_water.wesl`; leave PDE physics untouched.
- Tests: headless — weather pass materials sync uniforms; world-cell emitter emits only inside view; no particles whose origin is the explorer except step splashes; wetness/snow rates match table ranges; disabling weather FX leaves gameplay fields intact.

### M3 — Life and flora

- `sky.rs::sync_fireflies`: biome density (cell-cached biome/water), weather factor, temp/humidity; keep pool and hashes.
- `water_live.rs`: compute `WeatherActivity` per actor from the matrix, smoothing and special modifiers; add shelter/hide states where missing; never alter homes or reach bands. Add `WaterActivity` helper in `weather.rs` for testability.
- Flora: wind drives sway; leaves/petals emitters; wet/snow look via M2 uniforms; glowcap humidity boost; canopy shelter test for explorer (optional this slice).
- Tests: headless — rain hides fireflies; frogs bounce after rain; dragonfly factor 0 in rain and at night; actor homes unchanged across weather; firefly cells respect biome density (maybe pure helper test).

### M4 — Accessibility / polish / optional lightning

- `WeatherConfig` settings resource (`weather_fx: Off|Reduced|Full`, `lightning: Off|Gentle|Full`, `temperature_unit`, maybe `calm_weather_only`), persisted later with settings; keyboard toggle for weather FX if needed; no conflict with existing `H`, `Z`, `O`, `Q`, `J`.
- Lightning system (if included): bolt sprite pool, schedule, safe flash uniform; thunder audio hook only when audio exists; captions later.
- Tests: settings clamp flash schedule to ≥3–5 s; reduced/off modes zero the relevant uniforms; rain never produces a flash beyond cap.

### Later PRs

Season clock + biome season weights; weather forecast item/UI; fire/flame exposure; snow movement slow; wind projectile drift; comfort/warmth; weather-gated fishing; NPC schedules; weather audio; weather-aware world-life dynamic sprites (lily open/closed, wrack line).

---

## 9. Open questions / decisions for the lead

1. **Weather cadence vs. day length.** With a 300 s day, a 3 in-game-hour forecast slot is only 37.5 s real. The drift-field model evolves continuously, so there is no hard cadence; the question is how fast to let `u` drift and how much the wheel boundaries move. Recommendation: slow drift (fronts take ~1–3 in-game days to cross a biome) plus hour multipliers; no per-frame reroll. If the game later has longer days, everything scales with in-game hours automatically.
2. **HUD placement** — top-right corner vs. next to the existing clock in the dev HUD. Recommendation: top-right compact pill with safe-area margin, separate from the dev text.
3. **Do we allow weather gameplay effects with `weather_fx = Off`?** Recommendation yes (only visuals are disabled; gating/temperature remain). Needs product confirmation.
4. **Canopy shelter detection** — v1 "under any tree crown" approximation okay? Recommendation yes.
5. **Lightning in v1** — ship gentle visual lightning with the weather visuals, or defer to M4? Recommendation: ship it in M4 with `Gentle` default; the core weather (rain/snow/fog) does not need it.
6. **Permanent winter biomes vs. seasons** — currently Taiga/Alpine have no summer; should warm spells convert snow to drizzle? Recommendation: yes, temperature phase conversion already gives occasional thaw/drizzle without a calendar; full seasons later.
7. **Sleet** — worth a separate visual/audio or just label + rain/snow mix? Recommendation: label + mixed particle look, no separate mechanics.

---

## 10. Appendix — quick reference

### 10.1 Biome identity card (summary)

| Biome | Typical temp / diurnal | Wind (0..1) | Fog | Precip + wetness/snow | Must-have moments |
|---|---|---|---|---|---|
| Emerald Meadow | 7–15 °C / 8 | .20→.50 | .15–.40 dawn | Rain; snow only in cold snaps; wet grass, puddles, rain-darkened soil | Sunshower + rainbow; petal drift; dawn valley mist |
| Autumn Woodland | 6–14 °C / 9 | .30→.70 | .20–.45 morning | Drizzle/rain; wet leaf litter; first flakes | Leaf-gale; golden fog; crisp starry frost |
| Boreal Taiga | −4–4 °C / 7 | .20→.50 | .15–.35 | Snow (warm spell → rain); snow caps; melt | Aurora; snow hush; thaw drizzle |
| Snowy Alpine | −12–−2 °C / 9 | .40→.85 | .20–.50 | Snow only; accumulation + rime | Snow squall→blue clear; diamond dust/sun dogs |
| Gloamfen Marsh | 8–18 °C / 5 | .10→.35 | .35–.90 | Drizzle/rain; constant dampness; rare snow | Dawn mist + fireflies; fen thunder; glowcap bloom |
| Sunlit Savanna | 19–29 °C / 11 | .25→.60 | .05–.20 dawn | Wet-phase rain/storms; dry-phase dust | First rains; grass waves; dust devils |
| Sunbaked Desert | 22–32 °C / 14 | .20→.65 | none (haze) | Rare rain; no snow; fast-drying sand | Heat shimmer; haboob; cold star night; desert rain |
| Rainforest | 22–30 °C / 5 | .10→.40 | .15–.35 | Rain/downpours, 44% wet kinds; steam | Cloudburst; sunlit rain; steam/drip; after-rain fireflies |
| Highland Rock | 0–8 °C / 8 | .45→.90 | .25–.60 | Rain/sleet/snow; rime | Cloud cap; rime dawn; wind-whipped rain |
| Coast overlay | diurnal ×0.6 | +.12 afternoon | sea fog dawn .3–.8 | Rain/storms; storm swell; rain rings | Sea fog; sea breeze; storm swell; rainbow |

### 10.2 Default HUD badge examples

```
[☀] 18°C Clear        [🌧] 12°C Rain        [❄] -4°C Snow
[🌫] 9°C Mist         [⛈] 21°C Thunderstorm  [🌪] 30°C Dust storm
[☀🌧] 19°C Sunshower  [🌬] 14°C Windy        [⊕] Sheltered
```

(Pixel icons are illustrative placeholders; author 16×16 ink-outlined glyphs in the game's palette.)

### 10.3 Test checklist (minimum)

- [ ] `biome_weights` sum to 100 for all 9 profiles.
- [ ] `WeatherField::sample` deterministic (seed/x/y/clock), spatially coherent, wind-advected.
- [ ] Rain→snow conversion at low temp; snow→rain at warm temp; no snow in Desert/Rainforest; no HeatHaze at night.
- [ ] Smoothing: cloud/precip/fog/wind/temperature time constants; kind hold ≥ 20 s; pause freezes.
- [ ] `sync_fireflies`: zero in rain/storm/snow; marsh clear damp night > meadow > savanna; exactly 0 in desert/alpine/highland.
- [ ] Fauna activity matrix: fish surface in drizzle/rain; frogs post-rain bonus; dragonflies zero at night/rain; crabs lower in rain; homes/`fauna_node_at` unchanged.
- [ ] No follower emitters in systems code: world-cell origins only; player FX only for player-caused splashes.
- [ ] Wetness/snow rates & caps per biome; puddle threshold; no tile re-bake triggered by weather.
- [ ] Sky uniforms: cloud coverage/wind smoothed; stars/moon occluded; night tint unaffected on clear nights.
- [ ] Accessibility: weather fx Off disables all weather visuals; lightning schedule ≥ 3–5 s; no full-screen white; settings respected.
- [ ] HUD: icon+label+temp update no flicker; contrast plate; H hides; labels match precipitation phase (Sleet).
- [ ] Screenshot harness: deterministic weather captures per biome (`TERRAIN_SHOT_WEATHER` + fixed clock).

---

## 11. Reconciliation with the in-tree `src/weather.rs` core (added after the first draft)

> **Snapshot ~2026-12-28 15:00.** While this brief was being written, a concurrent lane added a std-only, Bevy-free weather core at `src/weather.rs` (1,480 lines, 19 tests) and exported it from `src/lib.rs` (`pub mod weather;`). At scan time there were **no references to it from `src/smooth_terrain/`, `src/bin/terrain.rs`, or `water_live.rs`**, so the wiring work in Sections 2–6 still applies. Use `src/weather.rs` as the source of truth for core state and this brief for ecology, signature moments, day/night, HUD/accessibility and tuning. Do not write a second weather core.
>
> `docs/research/weather-art-direction.md` (sibling lane) is the visual/art authority where it and this brief differ on tint, dither and shader craft.

### 11.1 What already exists (verified by reading)

| Piece | In `src/weather.rs` |
|---|---|
| Biome palettes | `biome_weather_profile(Biome)` for all 9 biomes; 11 weights each, summing to 100 (tested); per-biome `temp_bias_c`, `diurnal_swing_c`, `precip_scale`, `fog_scale`, `wind_scale`, `dust_scale`, `lightning_scale`, `humidity_bias`, `change_chance`, `firefly_affinity` |
| Kinds | 11: `Clear, Fair, Overcast, Mist, Drizzle, Rain, Thunderstorm, Snow, Blizzard, DustStorm, Gale`; `WeatherKind::base_params()` gives continuous `cloud, rain, snow, storm, fog, wind, gusts, dust, leaves, humidity, lightning` + `temp_offset_c` |
| Spatial field | `WEATHER_CELL_PX = 1280.0`, `WEATHER_EPOCH_SECS = 120.0`; four-cell bilinear blend (`sample_cell_blend`, `cell_corners`), semi-Markov persistence gate (`cell_kind`, `change_chance`), daypart bias (`Daypart` × `DAYPART_MULT`), `classify_params` |
| Resolution | `resolve_natural_target(&blend, local_biome, temp_field, time_of_day)` — biome scaling, `temp_c = -8 + 38·temp_field + temp_bias + cell temp offset + swing`, rain↔snow phase around 0.5–2.5 °C, precipitation scaled by biome (desert evaporation); `resolve_forced_target` for debug |
| State | `WeatherState` (clock, epoch, smoothed `params`, temperature τ ≈ 22 s, `wetness`, `snow_cover`, `LightningState`); `step(dt, target)`, `snap_to_target`, `reset_for_seed`, `epoch_at`, `firefly_factor`; `#[derive(Clone, PartialEq)]`/snapshot-friendly |
| Lightning | `LIGHTNING_MIN_GAP_SECS = 3.0`, `LIGHTNING_FLASH_MAX = 0.34`; 1–2 pulses, 0.28–0.42 s envelope; next strike 4.5–13.5 s scaled by charge, capped by the 3 s minimum; deterministic from seed/serial |
| Ground | Rain soak ~`0.105 · rain^0.85 · (1 − 0.55·wetness)` per second; drying from sun/warmth/wind; snow accumulates only at `temp ≤ 1.5 °C`; warmth/rain melt; melted snow adds a little wetness |
| Fireflies | `firefly_factor()` suppresses rain/snow/storm (clamped), wind > 0.55, fog > 0.72. No temperature, humidity or biome-affinity factor yet |

### 11.2 Mapping this brief's 14 kinds onto the shipped 11

| This brief | `src/weather.rs` | How to express it |
|---|---|---|
| Clear | Clear | same |
| Fair | Fair | same |
| Overcast | Overcast | same |
| Fog | Mist | label "Mist" (dawn/marsh) or "Fog" from the same state |
| Drizzle | Drizzle | same |
| Rain | Rain | same |
| Downpour | Thunderstorm / high `params.rain` | Rain 0.72 vs Thunderstorm 1.0; downpour visuals can key off continuous `rain`, with an optional "Downpour" label when storm is low and rain is high |
| Thunderstorm | Thunderstorm | same |
| Snow | Snow | same |
| SnowSquall | Blizzard | use Blizzard; "Snow squall" is a nicer HUD label if desired |
| Windy | Gale | label "Windy" below wind 0.68, "Gale" above |
| HeatHaze | — (no kind) | Derive a flag: desert/savanna + midday + `cloud < 0.25` + `temp_c > 28`; drives label and heat-shimmer shader, not a core kind |
| DustStorm | Dust Storm | same |
| Sunshower | — (no kind) | Derive a flag: `0.05 < rain < 0.35`, `cloud < 0.5`, daylight, `temp_c > 14`; drives rainbow/glints and the after-rain moments |

### 11.3 Concrete follow-ups for the shipped core

1. **Bevy wrapper.** Add a small resource (`WeatherRuntime` or similar) around the `weather::WeatherState` in `SmoothTerrainPlugin`. Each 2–4 Hz: `sample_cell_blend(seed, x, y, state.epoch, Daypart::from_time_of_day(sky.time_of_day), |bx, by| terrain.biome_at(bx, by))`; then `resolve_natural_target(&blend, local_biome, terrain.climate_point(x, y).0, sky.time_of_day)`; then `state.step(dt, &target)`. Cache cell biome queries. The module comment says the weather clock advances even while the day cycle is paused; decide: for cozy consistency I recommend freezing `step` while `SkyState.auto_cycle` is false (so `P` holds the whole sky), otherwise weather changes while the day clock stands still. Sample at camera/explorer for the single shared local sky; the field is already local in world space.
2. **Firefly affinity values need a hard-zero for non-habitats.** Shipped: Meadow 1.00, Autumn 0.75, Taiga 0.50, Alpine 0.15, Marsh 1.35, Savanna 0.85, Desert 0.20, Rainforest 1.15, Highland 0.25. At occupancy 0.28 even 0.15–0.25 puts visible fireflies in the Snowy Alpine, Desert and Highland Rock. Change Alpine/Desert/Highland to 0.0, Taiga to ~0.10–0.15, Savanna to ~0.20, keep Marsh highest. Then in `sync_fireflies`: `density = FIREFLY_DENSITY * profile.firefly_affinity * state.firefly_factor()` and gate by the biome/water at the **cell** (cached), not the camera biome.
3. **Firefly extras.** Extend `firefly_factor` with a temperature gate (`smoothstep(8 °C, 14 °C, temperature_c)`), a humidity factor (`0.65 + 0.35 * params.humidity`), and an after-rain ×1.2 for ~60 s. Add `WeatherState::rain_ended_at` (seconds) or a `previous_rain` + cooldown; `wetness` alone cannot distinguish "raining now" from "rained recently" well enough for the frog/firefly post-rain beats.
4. **Fauna activity helper.** Add `activity_factor(kind, &WeatherState) -> f32` (pure, tested) using the 3.2 matrix: Clear/Fair → C/F column, Overcast → O, Mist → Fg, Drizzle → Dz, Rain → Rn, Thunderstorm → St, Snow → Sn, Blizzard → Sq, DustStorm → Ht, Gale → Wd. Treat HeatHaze as `DustStorm`/derived conditions for dragonfly/crab. Add the time-of-day and post-rain modifiers there. Wire it into `update_live_fauna` with 2–5 s eased per-actor activity and shelter states; keep `fauna_node_at` untouched.
5. **Shelter and exposure.** `WeatherState` soaks/dries internally from `params`, so an explorer under a canopy will still see the global wetness rise. v1 cheap fix: expose a `shelter: bool` and let the HUD/comfort read a local `exposure_wetness` derived value; for the visual world, global wetness is acceptable. If wetness must differ under trees, add an `exposure: f32` argument to a new `step_with_exposure` or scale the target before `step` (keeping the public `step` for tests).
6. **Wind drift of fronts.** Cells are static coordinates with epoch rerolls; weather does not travel with wind. If travelling fronts matter for feel, offset `(x, y)` by `wind_dir * WEATHER_DRIFT * clock` inside the sampling wrapper before `cell_corners`, or accept "epoch + walking" as the temporal model. This is a feel choice, not a correctness bug.
7. **Lightning safety defaults.** The shipped scheduler is already close: 1–2 pulses inside 0.28–0.42 s is at most 2 flashes within a second (WCAG 2.3.1 allows up to 3), and flash peak is 0.34. Still required before shipping: a `WeatherSettings` exposure level (Full / Gentle / Off, default Gentle), an overlay implementation that keeps the flash localized (clamped luminance delta and area, no full-screen white), a minimum average gap around 3–5 s, and no lightning at all in Reduced/Off. Do not turn the double-pulse into a 3-pulse burst.
8. **Daypart tuning.** Shipped dayparts: Dawn 0.20–0.32, Morning 0.32–0.55, Afternoon 0.55–0.69, Evening 0.69–0.82, Night 0.82–0.20. Multipliers are milder than Section 2.6 (Mist dawn 2.1 vs my 3.0; Thunderstorm afternoon 2.3 vs 2.5; DustStorm afternoon 1.9). That is a fine conservative start; existing tests already assert dawn mist > 2× midday and afternoon storms > 2× night. If biome identity feels weak in playtests, raise `Mist` at dawn and `DustStorm` in the afternoon, not the overall variance. Remember the afternoon window ends at 0.69 (16:33) in the shipped `Daypart`, earlier than this brief's 0.75 (18:00); decide which you want before tuning (my afternoon thunder window is 14:00–18:00).
9. **Derived signature flags.** Add computed, serializable flags to the local sample (no new `WeatherKind` variants needed): `heat_haze`, `sunshower`, `aurora` (night, clear, `temp_c < -5`, taiga/alpine), `diamond_dust` (clear, morning, `temp_c < -8`, alpine), `sea_fog` (coast + dawn + mist), `rainbow_window` (rain ended recently, low sun, cloud 0.25–0.65). The HUD can show the derived label, and shaders read the flags.
10. **Tests to add on the integration side.** Pause freezes `WeatherState.clock`; `sync_fireflies` density = 0 for desert/alpine/highland cells; activity matrix values; post-rain frog window; HUD label matches `ResolvedTarget.kind.name()` with overrides; lightning exposure settings; deterministic screenshots via `TERRAIN_WEATHER`. The 19 tests inside `weather.rs` already cover profiles, determinism, cell border continuity, daypart frequency bias, smoothing, wetness/snow, lightning timing and firefly suppression.

*Section 11 was appended after re-reading the tree at ~15:00; the concurrent lane may have moved on since.*

---

*End of brief. No repository source files were modified; this file is the only artifact.*
