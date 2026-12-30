# world_bake — smooth-terrain world prop manifest + atlas baker

Standalone Rust tool that gives the Godot main world its prop art without linking the
Bevy game crate or reading `godot/tests/golden/`. It enumerates every
`(Biome, PropKind, variant)` exactly like `PropArt::build` in
`src/smooth_terrain/runtime.rs` and writes:

| Output (under `godot/assets/world/`) | Contents |
|---|---|
| `manifest.json` | 1215 prop entries (biome, kind, variant, atlas file + rect `[x,y,w,h]`, `base_offset_y`, `base_row`, footprints, rock/tree flags, canopy split row, …) + biome / prop-kind / grass / rock / counts tables |
| `flora_atlas.png` | byte-identical copy of `assets/flora/flora_atlas.png` (4064×944) |
| `grass_atlas.png` | byte-identical copy of `assets/grass/grass_atlas.png` (512×88) |
| `rock_atlas.png` | byte-identical copy of `assets/rocks/rock_atlas.png` (1020×1000) |
| `imported_rock_atlas.png` | byte-identical copy of `assets/rocks/imported_atlas.png` (1024×780) — Klyssilla/Yavuz imported rocks |

Full schema, anchor conventions, verification evidence and limitations:
[`godot/docs/research/09b-world-art.md`](../../docs/research/09b-world-art.md).

## Why no `pixel_water_sim` dependency

The root Bevy crate's library target is huge (Bevy 0.20) and currently fails to compile in
an unrelated module (`src/smooth_terrain/water_world.rs`). Like `godot/tools/ref_dump`, this
crate `#[path]`-includes only the **unmodified** original source files the prop art needs:

* `src/terrain/{art,flora_atlas,flora_data,grass_atlas,grass_data,rock_atlas,rock_data,rock_import,rock_import_data}.rs`
* `src/smooth_terrain/art.rs` (the smooth biome/kind → classic mapping + `prop_sprite`)

Their `include_bytes!`/`include_str!` still resolve relative to the original file, so the
embedded atlas bytes are the ones the game compiles in. `src/player_art.rs` is only
referenced by unused player wrappers in `smooth_terrain/art.rs` and is stubbed
(`src/lib.rs`). Dependencies: `image` (PNG decode), `sha2`, `terrain_engine`,
`terrain_smooth` (path deps, both std-only). **No Bevy in the dependency graph.**

The tool mirrors the atlas-selection logic of `flora_sprite_for` / `grass_sprite_for` /
`rock_sprite_for` (those return pixels, not rects) and the runtime metadata helpers
(`prop_solid_footprints_for`, `tree_canopy_split_y`; copied from
`src/smooth_terrain/runtime.rs` because that file is a Bevy adapter), then verifies each
resolved rect against `prop_sprite()`'s pixels. Any mismatch falls back to a pixel-hash
search over all atlas entries and is printed as a warning; a real miss is a hard error.

## Build and run

```bash
cd "/home/devank/Projects/that one rpg game/godot/tools/world_bake"
CARGO_TARGET_DIR="$PWD/target" cargo build --release --offline    # builds in ~30 s cold (32 crates, no Bevy)
./target/release/world_bake                                      # writes godot/assets/world/
./target/release/world_bake --check                              # verify existing output, write nothing
./target/release/world_bake --out /some/dir                      # alternate output dir
```

`--offline` needs the crates in the local cargo cache (`image 0.25.10`, `sha2 0.11.3`, same
versions as `godot/tools/ref_dump`); drop `--offline` if the cache is cold.

Measured on this machine (2026-12-28, release):

| Step | Time |
|---|---|
| cold `cargo build --release --offline` (own `target/`) | 29.4 s |
| `world_bake` bake + verify + write | ~0.25–0.30 s |
| `world_bake --check` | ~0.25 s |

Output is deterministic: two consecutive runs produce byte-identical atlas copies and
manifest (sha256 in `09b-world-art.md`).

## Layout

```
godot/tools/world_bake/
├── Cargo.toml, Cargo.lock, .gitignore   # own target/ = 96 MB (do not use /tmp: it is small)
├── src/lib.rs                           # module tree + stub player_art
├── src/terrain/mod.rs                   # #[path] include of the Bevy terrain art/data files
├── src/smooth_terrain/mod.rs            # #[path] include of src/smooth_terrain/art.rs
├── check_assets.gd                      # optional Godot 4.8 headless verifier for assets/world + assets/player
└── src/main.rs                          # bake: enumerate, resolve, verify, emit manifest + copy atlases
```

`check_assets.gd` is an optional Godot 4.8 headless verifier for the output (JSON parse,
counts, rect bounds, atlas decode, player loader):

```bash
# from the repo root
godot --headless --path godot --script "$PWD/godot/tools/world_bake/check_assets.gd"
```

## Player assets are separate

`godot/assets/player/` (`atlas.png` 120×3328, `manifest.json`, `shadow_0..2.png`) is a
plain copy of the goldens produced by `godot/tools/ref_dump` (`ref_dump player`) from
`godot/tests/golden/player/`; `tests/golden` is `.gdignore`d, `assets/player` is not.
`godot/scripts/player_art.gd` already searches `res://assets/player/manifest.json` and
`res://assets/player/` for shadows (checked — no script edit needed). Regenerate the
player set with ref_dump and re-copy the five files; `world_bake` does not touch them.
