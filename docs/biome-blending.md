# Biome Blending & Calm Terrain Paint

Status: implemented 2026-12-27. Owner: project terrain/art direction. Files live in
`crates/terrain_smooth/src/{biome.rs,field.rs,paint.rs}`; previews live in
`target/biome_previews/`.

This pass fixes two connected complaints about the smooth-heightfield showcase:

1. **Biomes changed too fast** — crossing a border flipped the palette every few steps,
   and walking past a mesa or mountain rim snapped into Snowy Alpine / Highland Rock.
2. **Uneven terrain paint** — the floor read as a camo quilt of dark/light blobs, hill bands
   striped per tier, sand mixed blob-wise, and irregular texture clumps on non-grass hills.

The pass is deliberately broad but conservative: all nine biomes, the G1 grass floor, the
`V` G1/Classic ground toggle, trails, cliffs, water, props and the height hierarchy stay intact.

---

## 1. Root causes found

Measured with the probe scripts now under `crates/terrain_smooth/examples/`
(`blend_scale.rs`, `biome_diag.rs`, `corridor_diag.rs`, `biome_preview.rs`):

| Cause | Evidence |
|---|---|
| **Elevation overlay used the terraced cliff height.** `Sample::elev = (qv − 3)/2.2 + drift` where `qv` is the sharp-stepped tier coordinate (`terrain_q`). Mesa tops (qv 4.5/6.5) and mountain benches jump discontinuously at their cliff wall, so the highland/snow biome appeared the moment the wall was climbed and vanished at the foot. | 85–95 % of all hard biome label flips along probe transects involved SnowyAlpine or HighlandRock. |
| **Narrow classification bands.** Lowland temperature/moisture band was 0.014 climate units; elevation overlay band also 0.014. | Median blend band on probe transects was **8–32 px** (mean 48–93 px). |
| **Lobe-island blend.** `biome_fringe` used a 2-D clump field to choose whole 20–60 px patch islands of the runner-up biome, then quantized 3 mix rims. | Borders looked like interlocking camo islands; a 96 px patch around a border held mostly pure patches and hard pure/pure edges. |
| **Choppy biome warp.** The biome climate warp had a 45–55 px medium octave + 140 px octave. | Borders wobbled faster than a walk. |
| **Overlapping floor tone fields.** Non-soft flats combined cluster and pat thresholds plus hshade; valleys used a per-pixel dither step; soft hills added a per-tier `rise` sine + band warp; non-grass soft hills added 36 px dark/light clump blobs. | Camo-quilt lowlands, stripey hills, dark blobs on Taiga/Alpine soft slopes, speckled valley edges. |
| **Beach/sand blobs.** `sand_col` switched between `sand_hi` and `sand_mid` on `cluster`/`pat` thresholds; beach palette used three ad-hoc thresholds. | Large golden-beige patch islands across coastal flats. |

---

## 2. What changed

### 2.1 Biome weights — wide, slow hand-overs (`biome.rs`)

- `CLIMATE_BAND` **0.014 → 0.028** (2× the old fringe); thresholds stay cold/hot at 0.40/0.60,
  dry/wet at 0.40/0.60. The 3×3 lowland lattice is unchanged; every cross-over is twice as wide
  and, combined with the smooth border mix, spans a long distance.
- New `ELEV_BAND = 0.110` (was sharing 0.014) for the highland/snow overlay; high ground
  blends over ≈ 0.22 elevation units.
- Weights are normalised defensively.
- `dither_biome` is untouched.

### 2.2 Smooth macro elevation for biome classification (`field.rs`)

New `bio_elevation(seeds, wx, wy, he, valley)` replaces `(qv−3)/2.2 + 0.14·drift` everywhere
`Sample::elev` is produced or probed (`build_nodes`, `probe_at`, `worldmap_pixels`, via new
`SmoothTerrain::bio_elev_xy`):

```
h    = he · (1 − 0.85·valley)          // continuous macro land height, valley-carved
base = smoothstep((h − 0.50) / 0.25)   // only real mountains classify as highland/snow
elev = clamp(base + 0.05·elev_drift, 0, 1)
```

Effect: **mesas and cliff rims no longer change biome at the wall** — a lowland mesa stays in
its lowland biome (its grass/trees/rocks too), while Snowy Alpine and Highland Rock appear as
broad, continuous mountain zones that blend in over wide elevation bands. The `Sample::elev`
value itself remains a `0..=1` elevation overlay used by props, reach, world-life and paint
(so everything stays consistent through the same field).

### 2.3 Border composition — smooth stepped gradient (`paint.rs`)

- `biome_warp` now has only low-frequency warp terms (~300–600 px wavelengths); the 45–55 px
  octave is gone.
- `biome_fringe` no longer picks lobe islands. The top-two weight share raises the palette mix
  through **12 fine quantized steps** (0, 1/24, 2/24 … 12/24 = 50 %) over the entire transition
  zone. The contour is bent only by the climate warp; there is no local clump/wobble that
  would turn slow gradients into patch islands.
- `blend_biome_def` still mixes ground, cliff/lip/outline, ramp, detail accents by the current
  step; the dominant biome keeps its identity (detail style, props, wall shape) and switches at
  the 50/50 line inside the wide zone, so every material changes on the same contour.
- Beach palette uses the same smooth `mix`; sand bands now follow shore-parallel contours
  (`coast` ranges with one slow along-shore wobble) instead of cluster/pat blobs.

### 2.4 Calm floor and hill paint (`paint.rs`)

- **Flat non-soft floor:** only one broad field (`cluster`) may add ±1, with rarer thresholds
  (+0.46 / −0.50); the overlapping `pat` and extra `hshade` tone jumps are removed. Inside a
  biome blend zone (`frac_lo > 0.06`) the flat floor tone is held at the base tone so the
  palette gradient is not patch-worked.
- **Valley-edge:** the per-pixel dither (`if du < v`) is replaced by a smooth contour plus
  low-frequency meander, so valley floors no longer speckle.
- **Soft hills:** the per-tier `rise` sine and band warp are removed. `tone = floor(base_c +
  0.98·sun + shade_warp + 0.5)` where `sun` is the 12 px-stencil slope normal along the
  north-west light and `shade_warp` is a slow low-frequency meander. Result: one soft light
  side / one soft shade side per hill over the continuous upland base, no stripes per tier.
- **Non-grass soft-hill texture:** clumps are rarer and lower-contrast (`big > 0.50 −
  1.8·sparse && med > 0.32`, dark `big < −0.56 + 0.8·sparse && med < −0.16`), removing dark
  stains on Taiga / Alpine / Highland slopes.
- **Grass floors** still use the project-owned G1 stamp library (see `docs/grass-design.md`)
  and remain switchable to the classic mottled ground with `V`.

---

## 3. Measured effect

### Blend width and flips

`examples/blend_scale.rs` samples 21 horizontal transects (y = −1600…1600 px, step 160) across
x = −3000…3000 px (8 px step, land only) and measures (a) hard biome-label flips and (b) the
contiguous zone around each flip where the runner-up share is ≥ 4 %. "Before" = the old
terraced-elevation overlay + 0.014 bands; "after" = smooth macro elevation + 0.040/0.110 bands.

| Seed | Flips before → after | Median band before → after | Mean band after | p90 band after |
|---|---|---|---|---|
| 7 | 33 → 30 | 24 → **224 px** | 334 px | 992 px |
| 42 | 75 → 60 | 8 → **200 px** | 231 px | 592 px |
| 1337 | 51 → 17 | 8 → **152 px** | 190 px | 440 px |
| 2025 | 118 → 72 | 32 → **144 px** | 239 px | 768 px |

So crossing a biome boundary takes roughly **5–25× more ground** (median 144–224 px instead of
8–32 px, mean 190–334 px), and the mountain overlay's cliff-edge flips disappear; the hard-label
flips that remain come from real mountain-range and climate-belt crossings. (The "before" numbers
come from the pass-start snapshot with the old terraced elevation; `examples/blend_scale.rs`
now measures the actual crate weights for the "after" column.)

### Contract tests

Updated to the new art contracts and passing on the final tree snapshot:

- `biomes_are_large_seamless_and_all_present` — blend-band median now allowed up to 1600 px
  (observed tens-to-few-hundred px across runtime seeds; hard runs 912–1560 px at the last run;
  all seeds keep ≥8 biomes with ≥ 0.4 % share).
- `biome_transitions_are_wide_and_smoothly_blended` (replaces the old lobe test) — 160×160 px
  patches at borders show 61–234 distinct colours, 0 direct pure/pure edges, 10–12 distinct mix
  steps, and 47–82 % blended pixels.
- `surface_texture_covers_every_biome` — samples near-pure inland spots over a 97×97 px patch;
  passes all nine biomes (calm grass floors and low-contrast Highland rock allow two nearby
  tones; procedural floors require three).
- `dithered_transitions_are_textured_not_flat` — still passes.
- `painter_digest_is_stable` — refreshed for the new paint:
  `7:17c23834399e15fc 42:7b20ca57178e04fd 1337:db8b33abdb25fd14`.
- `all_biome_samples_are_found_and_never_trapped` — still passes with smooth macro elevation.
- `high_altitude_snow_and_rock_caps` — snow now follows macro elevation rather than only
  tier-7+ cliffs, so its candidate ground threshold was relaxed to tier-3+; snow caps, cliff
  rock and tall walls are still asserted on all three probe seeds.
- `cargo test --release -p terrain_smooth --lib` — 31 passed.

Other contract tests that were already failing in the concurrent lane's in-progress cliff/soft
work (`natural_cliffs_drop_multiple_tiers`, `smooth_cliffs_are_solid_sculpted_faces`,
`cliff_walls_fill_full_drops_and_are_not_overwritten`) were not touched by this pass.

---

## 4. Preview evidence (`target/biome_previews/`)

- `biome_blend_before_after_seed7.png` — same 4×3-tile coastal border corridor, before/after.
- `border_meadow_marsh_seed7_2x.png` (before, 19:35 snapshot) and
  `border_after_meadow_marsh_seed7_2x.png` (after).
- `spawn_after_grass_blend_props_3x.png` — current spawn view with G1 grass floor + G1 tufts,
  calm hills, clean shoreline bands.
- `spawn_after_grass_blend_noprops_3x.png` — same, no props.

The before/after corridor intentionally includes the wide coastal sand flat that made the old
blend look worst (beach + biome patches layered); other locations improved even more quietly by
removing hill stripes and valley speckle.
