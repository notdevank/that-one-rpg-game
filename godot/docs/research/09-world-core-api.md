# 09 — WorldCore: native smooth-terrain world core (GDExtension)

Status: **built, unit-tested and loaded on Godot 4.8** (`/usr/bin/godot` 4.8.stable). The
`WorldCore` class lives in the existing `godot/rust_core` GDExtension crate (`godot_core`)
next to `WaterCore` (which is unchanged and still passes its tests). The original Bevy repo
sources were not modified. Measured numbers and caveats are in §8–§10.

Everything below is the contract for the other Godot agents; anything marked **extra** is
beyond the original brief.

## 1. What it wraps / files

`WorldCore` owns one `terrain_smooth::SmoothTerrain` (the std-only crate the Bevy
`--bin terrain` showcase uses) and links it as a path dependency:

| file | change |
|---|---|
| `godot/rust_core/Cargo.toml` | **added dep** `terrain_smooth = { path = "../../crates/terrain_smooth" }` (pulls `water_beds` transitively); `[workspace]` standalone, external path deps fine |
| `godot/rust_core/src/lib.rs` | `mod world;` + `pub use world::WorldCore;` (no change to `WaterCore`) |
| `godot/rust_core/src/world/mod.rs` | `WorldCore` (`#[derive(GodotClass)] #[class(base=RefCounted, init)]`), pure `WorldState`, GDScript conversions |
| `godot/rust_core/src/world/movement.rs` | explorer movement: crate `advance_explorer` query + the Bevy `advance_explorer_smooth` / `solid_blocked` / `steer_candidates` composition (opt-in) |
| `godot/rust_core/src/world/water.rs` | normalized water depth + flow, lifted from `src/smooth_terrain/water_world.rs` (`classify_water`) |
| `godot/rust_core/src/world/tests.rs` | 13 headless tests (`cargo test`) + 1 ignored profiling probe |
| `godot/rust_core/build.sh` | comment only (now says WaterCore + WorldCore) |
| `godot/docs/research/09-world-core-api.md` | this document |

No Bevy code or other crate source was touched. `cargo test --manifest-path
crates/terrain_smooth/Cargo.toml` was run read-only (results in §2).

## 2. Build / test / smoke commands and results

```bash
# 1) Build GDExtension (debug) + copy to godot/bin/libgodot_core.so
bash godot/rust_core/build.sh
#    -> finished dev profile in ~8 s incremental; libgodot_core.so 226 MB (debug)

# 2) Rust tests (WaterCore + WorldCore headless)
cargo test --manifest-path godot/rust_core/Cargo.toml
#    -> running 43 tests: 42 passed; 0 failed; 1 ignored (probe_costs)
#       (29 water tests incl. parity_with_bevy_golden + 13 world tests)
cargo test --release --manifest-path godot/rust_core/Cargo.toml world::tests
#    -> 13 passed; 0 failed; 1 ignored  (~4.8 s)

# 3) crate's own tests, read-only (no repo files modified)
cargo test --manifest-path crates/terrain_smooth/Cargo.toml --release
#    -> 34 passed; 1 failed (see timing note below); the other suites in that run all passed

# 4) Godot 4.8 headless smoke in a temp project (/tmp/world_smoke)
mkdir -p /tmp/world_smoke/bin
cp godot/core.gdextension /tmp/world_smoke/
cp godot/bin/libgodot_core.so /tmp/world_smoke/bin/
# minimal project.godot (config_version=5, features "4.8", gl_compatibility) + smoke_world.gd
godot --headless --path /tmp/world_smoke --import     # exit 134 after writing .godot/extension_list.cfg (known cosmetic core dump)
godot --headless --path /tmp/world_smoke --script res://smoke_world.gd
#    -> "---- 12442 checks, 0 failures ----", exit 0

# 5) real project check (existing godot/.godot/extension_list.cfg -> res://core.gdextension)
#    godot --headless --path godot --script /tmp/check_real_project.gd
#    -> WorldCore exists: true | WaterCore exists: true
#       seed=7 spawn=[-657.52, -769.29] z=4.15384149551392
#       bake_tile(-3,-4): 119 ms, pixels=262144 props=10 relief=262144
#       move keys: x, y, blocked, blocked_axes, blocked_x, blocked_y, drop, dropped, drop_px,
#                  drop_from_x, drop_from_y, drop_x, drop_y, collider_blocked, steered, z,
#                  screen_y, water_depth  (drop=<null> on open ground)
```

Smoke test covers: `WorldCore` registered in ClassDB; `WaterCore` still registered and on
Beach; default state seed 7; `start(42)`/`start(7)` round trip; `find_spawn`; `height_at`,
`screen_y_at`, `biome_at`, `is_cliff_at`, `tier_at`, `water_depth_at`, `gradient_at`,
`water_flow_at`, `sample` key-by-key consistency; `bake_tile(0,0)` + 3×3 tiles around the
spawn tile (sizes, opaque alpha, prop dict keys/ranges/tile ownership, `screen_y == y − z`,
determinism); a real cliff drop through `move_explorer`; collider refusal `[[…]]` and
dictionary entries; collider registry + `solid_blocked`; `find_biome_sample`;
`terrain_seed_biome_name`/`prop_kind_name`/`variant_count`/`*_names`; `feet_half_extents`.
Actual smoke output excerpts (under concurrent agent load, see §8):

```
spawn = (-657.52, -769.29), z=4.15, find_spawn 0 ms
start(42) took 354 ms
bake_tile(0,0): 52 ms, 0 props, pixels 262144 bytes
spawn tile = (-3, -4)
9 tile bakes around spawn: ms each [153, 90, 59, 55, 76, 52, 53, 67, 55], total props 76
water scan: 11312 wet cells, first at (-229.5, -1379.5) depth 0.012
drop found at (-852.0, -872.8) step (0.0, 2.0) -> landing (-849.7, -859.6), drop_px 59.5
water flow found at (-1302.5, -1119.3): (-0.998286, 0.058529, 0.326234) depth 0.037 speed 0.326
---- 12442 checks, 0 failures ----
```

**Crate test timing note:** in the read-only `terrain_smooth --release` run,
`painter_tile_bake_timing` (a timing-only contract test in `tests/contract.rs`) failed while
several agents were building concurrently: best-of-2 avg **257.55 ms**, reference work
23.57 ms → contention factor capped at 4.00, budget 80 ms. Re-run alone at lower load
(load avg 3.3) it **passed**: avg **31.78 ms**, median 29.79 ms, max 45.07 ms, reference work
5.71 ms → factor 1.90, budget 38.1 ms. Nothing in `terrain_smooth` was changed; this is
machine load, and the crate's own budget is `20 ms × min(ref/3 ms, 4)`.

## 3. Enumerations (crate order — stable)

### Biomes (`Biome`, `Biome::ALL`, `biome_at`, prop `"biome"`, `terrain_seed_biome_name`)

| index | enum | name string |
|---|---|---|
| 0 | EmeraldMeadow | `Emerald Meadow` |
| 1 | AutumnWoodland | `Autumn Woodland` |
| 2 | BorealTaiga | `Boreal Taiga` |
| 3 | SnowyAlpine | `Snowy Alpine` |
| 4 | GloamfenMarsh | `Gloamfen Marsh` |
| 5 | SunlitSavanna | `Sunlit Savanna` |
| 6 | SunbakedDesert | `Sunbaked Desert` |
| 7 | Rainforest | `Rainforest` |
| 8 | HighlandRock | `Highland Rock` |

Out-of-range index in `terrain_seed_biome_name` → `"Unknown"`. `BakedTile` prop `"biome"` is
the **coupled-hydrology** biome the painter/props use (`biome_weights_coupled`), so it can
differ near ecotones from `biome_at(x, y)` (argmax of `Biome::from_climate`).

### Prop kinds (`PropKind`, `PropKind::ALL`, prop `"kind"`, `prop_kind_name`)

| index | enum | name string | variants (`variant` is 0..count−1) |
|---|---|---|---|
| 0 | Oak | `Oak` | 12 |
| 1 | AutumnOak | `Autumn Oak` | 12 |
| 2 | Pine | `Pine` | 12 |
| 3 | SnowPine | `Snow Pine` | 12 |
| 4 | Acacia | `Acacia` | 12 |
| 5 | JungleTree | `Jungle Tree` | 12 |
| 6 | DeadTree | `Dead Tree` | 12 |
| 7 | Cactus | `Cactus` | 8 |
| 8 | Rock | `Rock` | 20 |
| 9 | Bush | `Bush` | 6 |
| 10 | FlowerClump | `Flower Clump` | 4 |
| 11 | GrassTuft | `Grass Tuft` | 6 |
| 12 | Reeds | `Reeds` | 3 |
| 13 | Glowcap | `Glowcap` | 4 |

`prop_kind_name(i)` / `prop_variant_count(i)` return `"Unknown"` / `0` out of range.
The sprite key used by `world.gd` is `"%d,%d,%d" % [biome, kind, variant]`.

### Tiers

`tier_at(x, y)` = `terrain_smooth::tier_of_z(z)`, i.e. the height ladder
`tier_z(k) = 0 / 14 / 30 / 48 / 68 / 90 / 114 / 140 / 168` px for tiers 0..8 (non-uniform
`STEP_PX = [14,16,18,20,22,24,26,28]`). Same value the Bevy HUD shows. `sample()["tier"]` is
this number (not `tier_of_sample`, which counts signed contour distances).

## 4. Coordinate conventions

Same as `terrain_smooth` and the Bevy runtime:

* **World**: `x` right, `y` **down** (south/front), height `z` up; all world px (`f32`
  internally, exposed as `f64` floats).
* **Screen projection**: `screen_x = x`, `screen_y = y − z` (1:1 height projection; taller
  ground is drawn higher). `screen_y_at(x, y) == height_at`-based `y − z`.
* **Tiles**: screen-space 256×256 (`TILE_PX = 256`). Tile `(tx, ty)` covers the screen rect
  `[tx·256, (tx+1)·256) × [ty·256, (ty+1)·256)` in `(screen_x, screen_y)` — i.e.
  `tx = floor(x / 256)`, `ty = floor(screen_y / 256)`; **negative tiles use floor** (tile
  (−1, −1) covers screen `[-256, 0) × [-256, 0)`). Pixel `(c, r)` at byte offset
  `(r·256 + c)·4` is screen pixel `(tx·256 + c, ty·256 + r)`: row 0 is the **top** row of the
  tile (smallest screen_y). Pixels are RGBA8 **opaque** (A = 255), row-major.
* **Props**: `"props"` of `bake_tile(tx, ty)` are the props whose base belongs to that tile:
  `x ∈ [tx·256, (tx+1)·256)` and `round(screen_y) ∈ [ty·256, (ty+1)·256)` — every prop is
  emitted by exactly one tile, already sorted by `(screen_y, x, kind, variant)`. `x`, `y`,
  `screen_y` are world px; `screen_y = y − z(x, y)` (projected base row).
* **Relief** (`"relief"`): same 256×256 layout, bytes from `bake_tile_relief`: `R` = surface
  elevation px, `G` = gloss/wetness, `B` = surface kind (0 ground / 2 rock-cliff), `A` =
  elevated flag (per the crate's `bake_tile_relief` docs; not consumed by this core).
* **Feet point / colliders**: movement works on the explorer's feet point in world px.
  Prop collider ellipses are `[x, y, rx, ry]` world px (footprint ellipse before the 4.5 ×
  2.6 px feet-box expansion applied by `solid_blocked` / colliders).

## 5. `WorldCore` API (GDScript, RefCounted)

`ClassDB.instantiate("WorldCore")` or `WorldCore.new()`. A fresh instance is **already
started on seed 7** (`SEEDS[0]`) with its spawn computed, so every method is usable
immediately. Method names are snake_case exactly as below. `i64` args map to GDScript `int`,
`f64` to `float`.

### Lifecycle

| method | returns | notes |
|---|---|---|
| `start(seed: int)` | — | Rebuild `SmoothTerrain` for `seed` (i64 bits cast u64), compute spawn via `terrain.find_spawn()` (same as Bevy boot), **clear registered tile colliders**. Blocking and expensive: see §8. |
| `seed()` | int | Active seed (u64 bits as i64). |
| `find_spawn()` | `PackedFloat32Array` `[x, y]` | Spawn feet point in world px (walkable, dry, gentle ground near origin; deterministic per seed). |
| `spawn_z()` | float | `height_at` at the spawn point (extra). |

### Tile baking

| method | returns | notes |
|---|---|---|
| `bake_tile(tx: int, ty: int)` | Dictionary: `"pixels"`, `"props"`, `"relief"` | `"pixels"`: `PackedByteArray` 256·256·4 = 262144 RGBA8 opaque bytes. `"props"`: typed **`Array[Dictionary]`**, each `{"kind": int, "variant": int, "biome": int, "x": float, "y": float, "screen_y": float}`. `"relief"`: `PackedByteArray` 262144 bytes (see §4). Calls `SmoothTerrain::bake_tile_relief`. |
| `tile_px()` | int | 256 (extra). |

### Point queries (world px; `NaN`/non-finite is not supported except where noted)

| method | returns | meaning |
|---|---|---|
| `height_at(x, y)` | float | Ground height `z` in px (`0..=256`), `SmoothTerrain::height_at`. |
| `screen_y_at(x, y)` | float | `y − z(x, y)` — projected screen row. |
| `biome_at(x, y)` | int | Dominant biome index 0..8 (§3). |
| `is_cliff_at(x, y)` | bool | **Structural** cliff/wall predicate the walker uses: `<SmoothTerrain as HeightField>::is_cliff_at` = `is_cliff_sample(&sample) ‖ gradient > WALK_SLOPE_MAX (4.5)` (crisp cliff transitions + waterfall lips are walls; ramps/soft banks are not). |
| `tier_at(x, y)` | int | Tier 0..8 from `tier_of_z(z)` (extra). |
| `water_depth_at(x, y)` | float | Normalized world water depth: **`0.0` dry**, `0.01..=1.0` in water (0 waterline → 1 deepest). Same classifier as Bevy `water_world::water_at` (see §6). |
| `water_flow_at(x, y)` | `Vector3(fx, fy, speed)` | Water current: unit-ish direction in world axes + strength `0..=1`; `(0,0,0)` on dry land / still water. Same rules as Bevy `classify_water` flow fields. **Extra** hook consumed by `WorldPlayer` for river drift. |
| `gradient_at(x, y)` | `Vector2(dz/dx, dz/dy)` | Central differences, `e = 0.25 px`, same as `HeightField::gradient_at`; non-finite input → `(0,0)`. **Extra** hook consumed by `WorldPlayer` (slope speed / descent). |
| `sample(x, y)` | Dictionary: `"z"`, `"screen_y"`, `"biome"`, `"cliff"`, `"tier"`, `"water_depth"` | Combined query; each value equals the individual method (`z` float, `screen_y` float, `biome` int, `cliff` bool, `tier` int, `water_depth` float). |

### Movement

`move_explorer(from_x: float, from_y: float, dx: float, dy: float, opts: Dictionary = {}) -> Dictionary`

**Default behaviour = one crate `terrain_smooth::advance_explorer` query** on the
`SmoothTerrain` height field (axis-separated ≤ 2 px substeps, 9×5 feet box, structural
cliffs, drops resolved by `slide_to_rest` to a landing at the cliff base). No fan, no
steering, deterministic. Drops are **always reported** (the `allow_fall` filter lives in
`WorldPlayer` exactly like `runtime.rs` around `advance_explorer`). This is what
`godot/scripts/world_player.gd` calls: `move_explorer(x, y, dx, dy, {"allow_fall": true})`.

`opts` (all keys optional; `{}` or the 4-arg call are equivalent):

| key | type | default | meaning |
|---|---|---|---|
| `"steer"` | bool | `false` | When true, run the Bevy `advance_explorer_smooth` composition inside this call: direct x-then-y (clear drop authoritative when `allow_fall`), alternate y-then-x for diagonals, ±16°/±32° steering fan + axis slides around the intended direction, scored by progress − angle penalty (the constants from `runtime.rs`/`locomotion.rs`, replicated). Do **not** enable together with WorldPlayer's own orchestration. |
| `"colliders"` | Array | `[]` | Prop-footprint ellipses for this call only: entries `[x, y, rx, ry]` (world px), dictionaries `{"x","y","rx","ry"}`, or a `PackedVector4Array` of `(x, y, rx, ry)`. Expanded by 4.5 × 2.6 px feet half extents; a landing/endpoint inside one is refused (moving out/away is allowed). Only consulted when non-empty or `steer` is true. Colliders registered via `set_tile_colliders` are **not** applied implicitly here. |
| `"allow_fall"` | bool | `true` | When false a cliff drop is not taken (stays at `(from_x, from_y)`, `drop` null; with `steer` true the search slides along the ledge instead). |
| `"steer_x"`, `"steer_y"` | float | normalised `(dx, dy)` | Intended input direction for the fan/score (only with `steer` true). |

Return Dictionary keys (always present):

| key | type | meaning |
|---|---|---|
| `"x"`, `"y"` | float | Final feet point (equals the drop landing when a drop happened). |
| `"drop"` | `null` or `{"from": Vector2, "landing": Vector2}` | Crate `DropStart` — `from` = feet point before the dropping step, `landing` = `slide_to_rest` landing. `WorldPlayer.normalize_outcome` consumes exactly this shape. |
| `"dropped"` | bool | `drop != null`. |
| `"drop_px"` | float | Start z − landing z (≥ 0), `0.0` without drop. |
| `"drop_from_x"`, `"drop_from_y"`, `"drop_x"`, `"drop_y"` | float | Flat mirror of `drop` (start point / landing; equal to the final point when no drop). |
| `"blocked"` | bool | Requested displacement not achieved: true when not a drop and any requested axis fell short by > 0.05 px (wall, collider, steering slide). False for a clean full step and for a drop. |
| `"blocked_axes"` | int | Bitmask: 1 = x not completed, 2 = y not completed (0 for a drop). |
| `"blocked_x"`, `"blocked_y"` | bool | Convenience mirrors of the bits. |
| `"collider_blocked"` | bool | Some candidate was refused by a collider ellipse. |
| `"steered"` | bool | Accepted move came from the alternate-order / fan fallback (always false in default mode). |
| `"z"`, `"screen_y"` | float | Ground height and projected row at the final point. |
| `"water_depth"` | float | Normalized water depth at the final point (`0.0` dry). |

> **Contract note vs the original brief:** the brief sketched `"drop": bool`; the landed
> consumer (`godot/scripts/world_player.gd` + `tests/test_world_player.gd`, `MoveCore`
> mock) expects `"drop": null | {"from": Vector2, "landing": Vector2}`, so `"drop"` carries
> that object and the boolean lives in `"dropped"`. GDScript truthiness of the dictionary is
> still "has a drop" vs `null`. All other keys from the brief are present (`x`, `y`,
> `blocked`, `blocked_axes`, drop info).

#### Prop-collider registry (extra hooks for `WorldPlayer`'s `solid_blocked`)

| method | returns | meaning |
|---|---|---|
| `set_tile_colliders(tx, ty, colliders)` | int | Replace the collider ellipses registered for screen tile `(tx, ty)` (same entries as `"colliders"`; empty array clears the tile). Returns total registered colliders. Call after baking a tile with the solid props' footprints; call with `[]` (or `clear_tile_colliders`) when unloading the tile. |
| `clear_tile_colliders(tx, ty)` | int | Remove one tile's colliders; returns total. |
| `clear_colliders()` | — | Remove every registered collider. |
| `collider_count()` | int | Total registered colliders. |
| `solid_blocked(x0, y0, x1, y1)` | bool | Exact Bevy runtime `solid_blocked`: true when moving `(x0,y0) → (x1,y1)` enters or presses deeper into a registered footprint (ellipse expanded by 4.5 × 2.6 px feet half extents); moving out from inside/on the ellipse is allowed. `false` when nothing is registered. `move_explorer` itself is unaffected by the registry. |

`WorldPlayer` calls `solid_blocked(...)` automatically when the method exists; the tile
streamer (`world.gd`) must feed it via `set_tile_colliders`. World px footprint for a baked
prop `p`: for each manifest entry `[dx, dy, rx, ry]` in `prop_entries[key].footprints` →
`[p.x + dx, p.y + dy, rx, ry]` (sprite-local offsets, see `09b-world-art.md` §5.2).
**As of this doc `world.gd` does not yet register colliders** (prop blocking is dormant
until it does).

### Helpers / extras

| method | returns | meaning |
|---|---|---|
| `find_biome_sample(biome, near_tx, near_ty, max_tiles)` | Dictionary `{"found": bool, "x", "y", "z", "tile_x", "tile_y", "biome_share", "reachable", "tiles_scanned"}` | Crate `SmoothTerrain::find_biome_sample`: walkable landing in a rich tile of `biome` near tile `(near_tx, near_ty)`, ring search capped at `max_tiles` tiles. Out-of-range biome → `found=false`. When not found, numeric fields are 0 (`tiles_scanned` reports 0, not the real scan count). Measured costs/coverage in §8. |
| `terrain_seed_biome_name(biome: int)` | String | Biome name (§3), `"Unknown"` out of range. |
| `prop_kind_name(kind: int)` | String | Prop kind name (§3), `"Unknown"` out of range. |
| `prop_variant_count(kind: int)` | int | Variant count, `0` out of range. |
| `biome_names()` | `PackedStringArray` | 9 names in index order. |
| `prop_kind_names()` | `PackedStringArray` | 14 names in index order. |
| `feet_half_extents()` | `PackedFloat32Array` `[4.5, 2.6]` | Feet-box expansion used by colliders / `solid_blocked`. |

`start(seed)` resets the registered colliders. `seed()`/`find_spawn()`/queries are `&self`;
`start`, `set_tile_colliders`, `clear_*` are `&mut self`.

## 6. World water rules (depth + flow)

Bevy keeps the open-world water rules in the adapter (`src/smooth_terrain/water_world.rs`
`classify_water` / `water_at`), not in `terrain_smooth`, so `water.rs` re-implements the
depth and flow fields against the same public crate API. Per world point:

1. `s = terrain.sample_at(x, y)` (bilinear node sample with `coast`, `river`, `flow_x/y`);
   seed `terrain.seed() ^ 0x5EA1_7E57`; three value-noise octaves
   (`0.035/0.11 px⁻¹` shoreline wobble, `0.085/0.075` estuary front `^ 0xE57A_1CE5`).
2. Adaptive coast cover: `STATIC_COLLAR 0.0086` (+ `1.35·|∂coast/∂y|` when `coast ∈ (-0.06, 0.06)`),
   wobble only expands: `coast_n = s.coast + cover + max(0, n1·0.004 + n2·0.0015 + 0.00275)`.
3. If `coast_n > 0`: **coast/lake branch** — estuary `e = (1 − smoothstep(0.90,1.55, river + 0.35·est_n))·clamp`,
   `depth = clamp((coast·4.2 + 0.012)·(1 − 0.22e), 0.01, 1)`; flow only if `e > 0.02`
   (normalized `s.flow`, `speed = clamp(0.32 + 0.68·clamp(1 − river/0.94, 0.15, 1), 0.25, 1)`),
   otherwise still water.
4. Else if `river < 0.98 + max(0, n1·0.10 + n2·0.03 + 0.065)` → **river branch**:
   `t = clamp((river_edge − river)/(river_edge − 0.94), 0, 1)`,
   `river_depth = clamp(clamp(1 − river/0.94, 0, 1) + 0.06t, 0.01, 1)`; estuary blend toward the
   shallow sea depth near the coast (`coast_up = smoothstep(−0.16, 0, coast)`); flow =
   normalized `s.flow` (fallback `(1,0)`), `speed = clamp(0.30 + 0.70·river_depth, 0.25, 1)`.
5. Otherwise dry (`None` → depth 0.0, flow `(0,0,0)`).

Caveats:
* Only **depth** and **flow** are reproduced. Water **style** (0 Ocean, 1 Beach, 2 Pond,
  3 Cenote, 4 River, 5 Swamp), shoreline fade alpha, estuary scalar, per-style flow maps and
  bed art are **not** exposed by `WorldCore` (the water overlay/shaders are outside this
  slice).
* Depth values are `f32` → `f64`; the minimum `0.01f32` reads as `0.009999999776…` in
  GDScript, so test `depth > 0.0`, not `depth >= 0.01`.
* Bevy's wobble/cover can report water slightly outside `is_water` (`coast > 0 || river <
  0.96`); the spawn point was verified dry (`0.0`). Matches the Bevy rendered water.

## 7. Movement composition (what maps to what)

* **Default `move_explorer`** = `terrain_smooth::advance_explorer(&SmoothTerrain, from,
  (dx, dy))` exactly (the `HeightField for SmoothTerrain` impl: `slope_limit_at =
  WALK_SLOPE_MAX (4.5)`, `is_cliff_at = is_cliff_sample(sample) || slope > 4.5`).
* **`"steer": true`** = port of `runtime.rs::advance_explorer_smooth` (direct step → clear
  drop authoritative; alternate y-then-x for diagonals; `steer_candidates` fan: 0, ±0.28,
  ±0.56 rad + axis slides with `STEER_ANGLE_PENALTY 0.20` normalised to the widest angle;
  `STEER_DIRECT_ACCEPT 0.90`; candidate score `moved·ref_dir/len − penalty`, drops only from
  the direct step). Colliders (from `"colliders"`) substitute for the Bevy `ChunkCache`
  collider check in the same spots (`solid_blocked` on direct/candidates/landings).
* **`solid_blocked(colliders, from, to)`** = `runtime.rs::solid_blocked` verbatim:
  `rx = c.rx + 4.5`, `ry = c.ry + 2.6`; blocked when `to` is inside the expanded ellipse and
  (`from` was outside or `to` is deeper than `from`). `WorldPlayer` implements the
  `advance_explorer_smooth` orchestration in GDScript around the default pure query and
  this hook, so the two must not both apply steering (leave `"steer"` unset for it).
* The crate's feet box in `advance_explorer` is 9×5 (`FEET_HALF_W 4.5`, `FEET_HALF_H 2.5`);
  the Bevy runtime's prop-collider expansion (and `solid_blocked` here) uses 4.5 × **2.6**
  — kept as in the Bevy adapter.

## 8. Measured timings (this machine; concurrent-agent load noted)

Hardware: 12 logical CPUs, Arch Linux, Rust 1.100.1, release profile unless noted. Other
agents were building/testing Bevy concurrently during most measurements (load avg 3–7.5).

| operation | measured | notes |
|---|---|---|
| `WorldState::for_seed(7)` (build terrain + `find_spawn`) | **720–780 ms** (release & debug), `start(42)` 354–870 ms | `find_spawn` alone **510–570 ms** (reachability reports); `SmoothTerrain::new` the rest (~60–70 ms origin region). One-time boot cost — do not call per frame; show loading / gate input. |
| `bake_tile(tx, ty)` total (pixels + props + relief) | quiet-ish (`terrain_smooth` timing test rerun, load 3.3): avg **31.8 ms**, median 29.8, max 45.1 over 27 tiles (seeds 7/42/1337, tiles −1..1) → contention factor 1.9 | Godot smoke, 9 tiles around spawn: `[153, 90, 59, 55, 76, 52, 53, 67, 55]` ms (load 3–6). profiling probe (`probe_costs`, release): per-tile rows 0–230 ms depending on tile/load (tile_grids 12–125 ms + bake); first bake of a region can include cache/region builds. Under heavy load (load ~6): 45–320 ms; earlier release probe averaged ~110 ms under load. |
| `tile_grids` alone (inside a bake) | 12–35 ms typical (16 ms at (0,0); 35 ms at spawn tile; 125 ms at far tile (20,−7) first touch incl. region hydro build) | grid + trail index + climate grid |
| point queries, 1000 calls | `height_at` 6.7 ms, `is_cliff_at` 6.75 ms, `biome_at` 1.6 ms, `water_depth_at` 0.15 ms | `height_at`/`is_cliff_at` include block-cache warm-up; steady state cheaper. Queries are cheap enough for per-frame HUD/camera/player use. |
| `find_biome_sample` (max_tiles=600, from spawn tile (−3,−4)) | Emerald Meadow 253 tiles/30 ms; Autumn Woodland 570/32 ms; Boreal Taiga 50/35 ms; Snowy Alpine 78/49 ms; Gloamfen Marsh 93/23 ms; Sunlit Savanna 258/24 ms; Sunbaked Desert 326/43 ms; Rainforest 261/24 ms; Highland Rock **not found in 600** (found at 1161 tiles/126 ms with max_tiles=1200) | cheap (~25–50 ms per search); `tiles_scanned` only reported on success. |

Recommendation for tile streaming: even at 30–50 ms per bake, bake **at most one tile per
frame** and use a loading/pause state when streaming many tiles (the Bevy comment's
"~8–12 ms/bake" does not hold on this machine/load). `start()` blocks for ~0.4–0.9 s.

## 9. Caveats / TODOs

* **Relief bytes**: returned as-is from `bake_tile_relief`; byte semantics documented from
  the crate source (R elevation, G gloss, B kind, A elevated flag) but not consumed or
  verified here.
* **Water style/flow/fade/bed**: not exposed (see §6). If the water overlay agent needs the
  style code (ocean/beach/pond/cenote/river/swamp), fade alpha or estuary, it must be added
  here (classifier is already mirrored for depth+flow, biome only affects style).
* **Tile colliders**: registry + `solid_blocked` are implemented, but the tile streamer
  (`world.gd`) does not register prop footprints yet. Manifest `footprints` are
  sprite-local; add `dx/dy` to the prop's world `x/y`.
* **`find_biome_sample`**: returns zeros for numeric fields when not found (cannot tell the
  real scanned count); `world.gd`'s `B` key uses `max_tiles = 24`, which is below the
  measured minimum (50 tiles for Boreal Taiga from the spawn tile; most biomes need 250–570;
  Highland Rock 1161). Suggest `max_tiles >= 1500` for the biome tour (~130–200 ms) or 600
  for most.
* **Threading**: call from the main thread. `SmoothTerrain` point/tile caches are behind
  `Mutex`, but `start`/collider mutation are `&mut self`; no async/threaded baking exists yet
  (future option if streaming hitches matter: worker thread + `call_deferred`).
* **Movement sampling**: default `move_explorer` uses `SmoothTerrain` point sampling (block
  cache) like Bevy's `advance_explorer_smooth(&world.terrain)`; tile painting samples its
  own tile `NodeGrid`. The crate's `grid_matches_on_the_fly_sampling` test asserts agreement
  within 1e-3 px. Terrain walker/colliders are deterministic; no randomness.
* **Prop count / ordering** matches `bake_tile_relief`; prop fire-clearings, world-life
  critters, weather and ground-grass overlays from the Bevy adapter are **not** part of
  `WorldCore` (other agents' slices).
* `MoveOpts` is a Rust newtype implementing `GodotConvert`/`GodotImmutable` around
  `VarDictionary` purely so `#[opt(default = …)]` can expose `opts: Dictionary = {}`
  (`VarDictionary` itself is not `GodotImmutable`). GDScript sees a normal `Dictionary`
  parameter with a default; ClassDB's method list shows 5 args, 4-arg calls work.
* Prop `"biome"` is the coupled-hydrology biome used by the painter, not `biome_at`.

## 10. Consumer notes / integration status

* `godot/scripts/world_player.gd` (landed by world-player) consumes `height_at`,
  `water_depth_at`, `biome_at`, `is_cliff_at`, `gradient_at` (optional), `move_explorer(x, y,
  dx, dy, {"allow_fall": true})` with `drop` null or `{from, landing}`, `solid_blocked` and
  `water_flow_at`. **All are implemented**: default `move_explorer` is the pure
  `advance_explorer` query with the `drop` object shape; `gradient_at`, `water_flow_at`,
  `solid_blocked` + `set_tile_colliders` are the optional hooks.
* `godot/scripts/world.gd` uses `core.start(seed)`, `core.find_spawn()` (`fx[0]` unsafely
  indexed — guarded? fine as long as size==2), `core.bake_tile(tx, ty)` (`pixels`, `props`
  with `x/y/screen_y/biome/kind/variant`), `core.height_at`, `core.screen_y_at`,
  `core.tier_at`, `core.biome_at`, `core.terrain_seed_biome_name(int)`,
  `core.find_biome_sample(biome, tx, ty, 24)`, `core.move_explorer` via `WorldPlayer` — all
  provided; only the `find_biome_sample` `max_tiles` and collider registration are open
  integration items (above).
* `WorldCore` and `WaterCore` coexist in one `.so`; `ClassDB.class_exists("WaterCore")`
  and its Beach start state were smoke-checked after the change.
* **world-player verification (real class, seed 7):** `godot --headless --path godot --script
  res://tests/test_world_player.gd` → **580 passed, 0 failed** (section [10] drives the real
  `WorldCore`; 534 pass in a bare project without the class). It exercised: `height_at` /
  `water_depth_at` / `biome_at` / `is_cliff_at` / `gradient_at` (== central diff e=0.25);
  `move_explorer` shapes parsed by `normalize_outcome` (extra keys ignored); a real cliff
  drop (-845.5,-877.3 → landing -836.8,-867.1, 51.06 px, heavy impact 1.0); deep water at
  (12.5,-1239.3) depth 0.50 (Swim posture, 11-row crop, tint alpha 150); flowing water
  (speed 0.39, depth 0.12) drifting 0.49 px in 8 frames along `water_flow_at`; collider
  registry (`set_tile_colliders(0,0,[[spawn.x+45, spawn.y, 20, 30]])`: walking right stops
  at dx 20.4 px vs 64.8 free, `solid_blocked` veto live, moving away allowed,
  `clear_colliders()` → 0); 150 frames walking/sprinting with projection/water posture and
  camera leash. Windowed: world.gd + world_visuals.gd + WorldPlayer/WorldCamera render the
  explorer on real terrain (seed 42) with wade/swim crops and tints in deep/waist water.
