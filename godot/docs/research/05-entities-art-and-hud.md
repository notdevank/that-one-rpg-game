# 05 — Entities, procedural art, HUD: port matrix

Status: research done by lead from source reading. All rendering is 2D in the fixed 480×270
view; all art is either embedded PNG parts layered in code or pixels painted directly in Rust.

## Player (`src/player.rs` 1501 lines + `src/player_art.rs` 1846 lines)

- Art: `PLAYER_W=20`, `PLAYER_H=32`; `player_art::frame(anim, Dir8, frame_index) -> SpriteImage`.
  11 clips × 8 facings (`PlayerAnim`, `Dir8`), built by layering PNG part sheets (World Build
  pack Body_A, embedded bytes) via `image` decode + `put_over` — deterministic output; contact
  shadows via `shadow_frame(level)` (3 sizes).
- Logic: `PlayerState` — walk 68 px/s, sprint 104, swim ×0.68; wade/swim depth from `WaterSim`
  (`wading_depth`, `can_player_enter/stand`); jump/hop, footstep ripples, movement trail; input
  WASD/arrows, Shift, Space; writes `CharReflectionUniform` (shader reflection + waterline ring)
  and `PlayerShadowOccluder` (shadow mask) every frame; sprite z 1.5, shadow z 1.05.
- Godot plan: **bake all clip frames to a PNG atlas** (reuse the Rust `player_art::frame`, a
  small `player_sheet`-style exporter — `src/bin/player_sheet.rs` already renders labelled
  sheets) → `AnimatedSprite2D`/`Sprite2D` + `SpriteFrames`; port movement/wade/swim logic to
  GDScript (1.5K lines, uses `WaterCore` queries). Or expose `frame()` via GDExtension later;
  baking is simpler and avoids per-frame FFI.
- Beach-slice essentials: idle/walk/jump/wade/swim + reflection uniform writes + shadow.

## Particles (`src/particles.rs` 4968 lines)

- Caps: `MAX_PARTICLES = 320`, `POOL_SIZE = MAX_PARTICLES`. Sprites are defined as ASCII pixel
  art (`ASCII_SPRITES`, `parse_ascii`), packed at startup into one atlas image
  (`make_atlas_image`, `pack_atlas`), with a fixed pool of 320 **Bevy sprite entities parented
  to the water canvas** (`ParticlePool`). Ambient effects tick at 8 FPS (`AMBIENT_TICK`).
- Kinds include splashes/drops/rings, wakes, waterfall spray + mist, fireflies, leaves, smoke
  etc. Physics in Rust: gravity 300, air drag 0.55, print drying timers (3.4 / 4.8 s).
- Inputs: `WaterParticleQueue` (splash bursts / rock smashes emitted by water + player),
  scene kind, flow field, wet sand.
- Godot options: (a) bake the atlas once from Rust (ASCII table) and port the particle
  simulation + pooling to GDScript, using a pool of `Sprite2D`s or one `Node2D._draw()` with
  `draw_texture_rect_region` (320 sprites is fine for either); (b) move the whole particle
  system into the Rust core and return per-frame draw list (`kind, frame, x, y, z, tint`) to
  GDScript. Recommendation: (b) if we want zero behaviour drift (4.9K lines of tuned spawn
  logic); start (a)-lite for the Beach slice (only wake/splash/footstep/ambient kinds needed).
- Memory note: for the eventual RPG, water gets only a minimal dithered movement trail — do
  not over-invest in porting every ambient particle kind.

## Fish (`src/waterflock.rs` 3258 lines) and critters (`src/critters.rs` 2715 lines)

- Both render into their own 480×270 CPU-painted canvas textures (`make_fish_image`,
  `make_critters_image`) drawn as single sprites at z 0.5 (fish) and 0.65 (critters). Fish =
  boids schooling / startle (`FishStartleQueue`), koi/minnows per scene; critters = scene-specific
  small creatures above lily pads/water.
- Godot plan: same pattern — `TextureRect`/`Sprite2D` with a 480×270 `ImageTexture` updated
  per tick from pixels computed in the Rust core (preferred for parity/perf). Defer to after the
  Beach slice unless Beach needs specific fish (Beach has minnows / koi per README).

## HUD (`src/hud.rs`)

- Bevy UI: bottom panel (`left/right 10`, `bottom 10`, `max_width 780`, padding 10×5, 1 px
  border, radius 4, bg `srgba(0.02,0.07,0.12,0.78)`, border `srgba(0.38,0.86,0.84,0.35)`,
  text `srgba(0.92,0.99,0.98,0.95)`, font size 12 px) with the line:
  `{scene} | 1/2/3/4/5/6 Scene  Tab Cycle | WASD Wade-Swim / Space Jump-Splash / Click Ripple | C(ON/OFF) B(ON/OFF) T(ON/OFF) R H | F(FX ON/OFF) P(Cycle ON/OFF) [ ] Time HH:MM | 480x270 @ 2x`
  (`H` toggles HUD, `F` FX, `P` cycle, `[`/`]` scrub time, `\` noon, `C` caustics, `B` dither,
  `T` ambient, `R` reset waves, `+`/`-`/`0` scale, `1..6`/`Tab` scenes, `Esc`?).
- Godot plan: `CanvasLayer(layer=100)` + `PanelContainer` + `Label` with a theme matching the
  colours above; default font at 12 px in the 480×270 view (Godot's default font is not Bevy's,
  expect slightly different glyphs; acceptable, or embed a pixel font later). The HUD is drawn
  above the post-process layer so it is not tonemapped.

## Weather (`src/weather.rs` 62 KB)

- Only used by the smooth-terrain world (`smooth_terrain::weather`), not by the fixed six
  water scenes. Defer with the terrain phase.

## Shader lab / preview bins

- `src/shader_lab` — visual experiments (HDR bloom/god rays/point lights etc.), not part of the
  game. Do not port.
- `src/bin/*_preview`, `player_sheet`, `perf_probe`, `desert`, `terrain_cells` — dev/test tools.
  Useful as **bake tools** (run the existing Rust bins to export PNG sheets for Godot), not
  user features. Port only what is needed for bakes/tests.

## Beach-slice entity scope (minimum)

1. `WaterCore` driven loop + water shader + sky + world FX passes (memo 03).
2. Player: atlas bake + GDScript controller (walk, wade, swim, jump), writes char reflection
   uniform + shadow mask silhouette; contact shadow sprite.
3. Particles: footstep/landing splash + minimal wake (per current water direction, minimal
   dithered trail) — reuse Rust emission logic if cheap, else GDScript.
4. HUD line + toggles (`C B T R H F P [ ] \ 1-6 Tab +/-/0`), scene switching only Beach first.
5. Fish/critters: defer unless Beach looks empty without them.

## Effort/risk

| Module | Effort | Risk |
|---|---|---|
| Player logic + atlas | M | med (movement/wade semantics must match) |
| Particles | L (full) / S (slice) | med-high (4.9K lines; perf of 320 sprites) |
| Fish / critters | M each (via Rust core) | low-med (canvas pattern is easy) |
| HUD | S | low |
| Weather | L (with terrain) | deferred |
