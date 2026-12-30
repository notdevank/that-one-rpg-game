# 01b — Pipeline verification: Godot 4.8 scaffold (P1)

Status: **verified with real windowed runs** on 2026-12-28 by the `scaffold-godot` subagent.
Environment: Godot `4.8.stable.arch_linux.6b1d9928d`, Forward+ / Vulkan, NVIDIA RTX 2050,
DISPLAY=:0 + Wayland niri, 1920x1080 screen. Everything below was executed; numbers are
from the capture logs of the runs quoted in "Commands".

The scaffold's own files: `project.godot`, `scenes/main.tscn`, `scripts/main.gd`,
`scripts/test_card.gd`, `scripts/capture.gd`, `scripts/post_fx.gd`,
`scripts/scale_controller.gd`, `shaders/post_process.gdshader`, `tests/test_pipeline.gd`,
`tests/pipeline_analyze_capture.py`, `icon.png`, this note.
No Bevy repo file was modified; no file owned by another subagent is referenced.

## TL;DR answers to memo 01's open questions

| Question | Answer |
|---|---|
| Does `hint_screen_texture` keep values > 1 under HDR 2D? | **Yes.** Screen sampling in the canvas_item post shader returns the exact HDR values (raw probe: 2.0 / 4.0 / 8.0 patch = `2.0000` / `4.0000` / `8.0000`). |
| Does `filter_linear_mipmap` on the screen texture give usable mips? | **Yes, but they are a Gaussian-blur pyramid of the UNthresholded screen**, rebuilt every frame from the pre-post screen (details below). Sampling LOD 8 returns **NaN** on this driver — cap at 7. |
| Is threshold-after-blur good enough for bloom? | **No** as the only mode: a 2.0 patch keeps no halo 3 px from its edge, a coloured 3.0 patch none at all. Default is therefore a single-pass **hybrid**: near levels (weights ~84%) threshold-then-blur with 13-tap kernels (level 0 = Bevy's first downsample incl. Karis average), far levels use the smooth screen mips. |
| Capture workflow under niri | Root viewport is always rendered at **480x270** regardless of the window shape niri grants; `root.get_texture().get_image()` is 480x270 **FORMAT_RGBH, linear**, byte-identical across runs. The engine's stretch transform maps window pixels to 480x270 mouse coordinates. No SubViewport fallback needed. |

## Commands and results

From the repository root (`/home/devank/Projects/that one rpg game`):

```bash
# headless settings / shader / scene test (exit 0 = pass)
godot --headless --path godot --script res://tests/test_pipeline.gd
#   -> PIPELINE TEST: 77 passed, 0 failed   (exit 0)
#   `--script tests/test_pipeline.gd` (relative, from repo root or from godot/) works too.

# script parse check (all of main.gd's helpers, exit 0, no output on success)
godot --headless --path godot --check-only --script res://scripts/main.gd

# default pipeline capture (bloom + tonemap), prints diagnostics + probe values
timeout 40 godot --path godot -- --capture /tmp/scaffold_capture.png --diag
# raw HDR screen passthrough (bloom off, tonemap off), gain 0.125 maps 0..8 into 0..1
timeout 40 godot --path godot -- --post raw --capture /tmp/scaffold_capture_raw.png --capture-gain 0.125
timeout 40 godot --path godot -- --bloom-mode mips --capture /tmp/scaffold_capture_mips.png
timeout 40 godot --path godot -- --post tonemap --capture /tmp/scaffold_capture_tonemap.png
timeout 60 godot --path godot -- --diag --scale-test --capture /tmp/scaffold_scale_test.png

# numeric checks on the PNG captures (exit 0 = pass)
python3 godot/tests/pipeline_analyze_capture.py final /tmp/scaffold_capture.png
#   -> final capture ...: 40 checks passed, 0 failed
python3 godot/tests/pipeline_analyze_capture.py raw /tmp/scaffold_capture_raw.png --gain 0.125
#   -> raw capture ...: 15 checks passed, 0 failed
```

SHA-256 of `/tmp/scaffold_capture.png` = `f3454ddd…53b2` — identical for a second run, for
`--bloom-mode taps`, for a `--diag --scale-test` run, and between a 960x540 window and a
niri-tiled 950x1000 window. The capture is deterministic.

## Files and their roles

| File | Role |
|---|---|
| `project.godot` | 480x270 base, 960x540 window override, resizable, stretch viewport/keep/integer, HDR 2D, nearest default, Forward+, MSAA 2D off. |
| `scenes/main.tscn` | `Main` (scripts/main.gd) → `World` (CanvasLayer 0) / `PostFX` (CanvasLayer 70) → `PostRect` (full-rect ColorRect, ShaderMaterial with all Bevy default parameters). |
| `scripts/main.gd` | Builds the test card into `World`; `+`/`-`/`0` window scaling keys; `--diag` (settings, window, transforms, mouse mapping); `--scale-test`; deterministic `--capture` flow (waits `--warmup` frames + `RenderingServer.frame_post_draw`, grabs, prints probes, saves PNG, quits 0/1). |
| `scripts/test_card.gd` | 480x270 `FORMAT_RGBAF` test card in linear light (see layout below). |
| `scripts/capture.gd` | Reusable capture API: `parse_args`, `grab`, `srgb_encode`/`srgb_decode`, `to_display_image`, `save_png`, `describe_image`. CLI flags: `--capture <path>`, `--capture-gain <g>`, `--capture-linear`, `--warmup <n>`, `--diag`, `--scale-test`; post overrides `--post final|raw|tonemap|bloom`, `--bloom-mode taps|mips`, `--bloom-intensity`, `--bloom-threshold`, `--bloom-lods`. |
| `scripts/post_fx.gd` | Bevy post constants, `apply_mode(material, mode)` for the four post modes, `describe(material)`. |
| `scripts/scale_controller.gd` | Integer window scaling mirroring Bevy's scale keys (see §7). |
| `shaders/post_process.gdshader` | Final post pass: bloom + Khronos PBR Neutral tonemap, outputs linear; all parameters are uniforms. |
| `tests/test_pipeline.gd` | Headless SceneTree test (project settings, shader load + uniforms, card data, scene loads/instantiates, post material wiring + Bevy defaults). |
| `tests/pipeline_analyze_capture.py` | Numeric checks of the PNG captures against the card layout, PBR Neutral and expected blob/halo behaviour. |
| `icon.png` | 128x128 pixel-art placeholder icon. |
| `docs/research/01b-…` | This note. |

### Test card layout (linear light, RGBAF; mirrored in `tests/pipeline_analyze_capture.py`)

Background `(0.015, 0.015, 0.02)`; black strip y 250..269.
1-px checkerboard `(8,8,64,48)` 0.85 / 0.02 (light when x+y even) · 1-px lines 0.90 at
(8..128, 64..120): vertical x=12,15,18,21 (y 66..110), horizontal y=66,69,72,75 (x 12..40),
diagonal (48,66)..(100,118) · grey ramp y 128..147, x=8+36i:
`0.02, 0.04, 0.08, 0.10, 0.20, 0.40, 0.60, 0.76, 0.80, 1.00` · colour bands y 152..171:
`(0.8,0.2,0.2) (0.2,0.8,0.2) (0.2,0.2,0.8) (0.8,0.8,0.2) (0.8,0.2,0.8) (0.2,0.8,0.8)
(0.76 grey) (1.0,0.5,0.2) (0.9 grey)` · overbright 16x16 patches y 180..195, x=8+28i:
`0.70, 0.95, 1.30, 2.0, 4.0, 8.0, (3.0,0.6,0.2), (0.3,0.6,3.0)` · small features isolated at
top right: 2x2 3.0 @(250,20), 1x1 4.0 @(262,20), 1x1 8.0 @(266,20), 3x3 2.0 @(274,20),
6x6 1.5 @(290,18), 6x6 1.05 @(306,18), 6x6 1.30 @(322,18), 6x6 0.70 @(338,18).

## 1. Root viewport, window, capture, niri

* `config/name="Emerald Cenote Lagoon — Godot"`, main scene `res://scenes/main.tscn`.
* Settings actually read back by `main.gd --diag` in the windowed run:
  `stretch=viewport aspect=keep scale_mode=integer hdr_2d=true default_filter=0
  renderer=forward_plus msaa_2d=0`.
* Window: project override 960x540; niri sometimes keeps 960x540 and sometimes tiles the new
  window to 950x1000 (both observed across runs). The default run used for the numbers below
  had `window.size=(950, 1000)`.
* **Root viewport IS the 480x270 canvas.** Under stretch `viewport`, `Viewport.size` reports
  the *window* size (950x1000) but `viewport.get_visible_rect()` is `480x270` and
  `get_texture().get_image()` is **480x270**. So with or without niri tiling, the capture is
  the deterministic 480x270 render; no SubViewport fallback is needed. (A SubViewport would
  only be needed if the root were ever rendered at window resolution, e.g. stretch mode
  `canvas_items`.)
* Image format from `get_texture().get_image()`: **FORMAT_RGBH** (half float, 3 channels),
  **linear light** — a shader-written 0.8 arrives as 0.8, `Color(0.2,0.5,0.2)` would arrive
  as its linear values, not as sRGB-display values. `Image.save_png()` on that image is
  therefore NOT the on-screen look. `scripts/capture.gd::save_png()` converts linear→sRGB
  itself (IEC 61966-2-1 curve, optional `--capture-gain` to compress HDR into a PNG,
  `--capture-linear` to keep raw linear bytes). Values > 1 would be clamped by an 8-bit PNG.
* Exact commands, test summary, analyzer results and capture hashes: see above.

## 2. HDR through `hint_screen_texture` — YES

`uniform sampler2D screen_tex : hint_screen_texture, filter_linear_mipmap, repeat_disable;`
with `--post raw` (tonemap off, bloom off → the post rect copies `texture(screen_tex, SCREEN_UV)`
to output) captured as RGBH, exact probe values (linear):

| probe | captured | card input |
|---|---|---|
| bg (300,60) | 0.0150, 0.0150, 0.0200 | 0.015, 0.015, 0.02 |
| checker light (8,8) | 0.8496 | 0.85 (half rounding) |
| checker dark (9,8) | 0.0200 | 0.02 |
| 1-px line (12,90) | 0.8999 | 0.90 |
| grey band 0.10 / 0.40 / 0.76 / 0.80 / 1.00 | 0.1000 / 0.3999 / 0.7598 / 0.7998 / 1.0000 | same |
| hot 0.70 / 0.95 / 1.30 | 0.6997 / 0.9497 / 1.2998 | same |
| **hot 2.0 / 4.0 / 8.0** | **2.0000 / 4.0000 / 8.0000** | same |
| hot (3.0,0.6,0.2) | 3.0000, 0.5996, 0.2000 | same |
| hot (0.3,0.6,3.0) | 0.2998, 0.5996, 3.0000 | same |
| 1-px 8.0 (266,20) | 8.0000 | 8.0 |
| black strip | 0.0000 | 0.0 |

The RGBH capture with `--capture-gain 0.125` also shows 2.0/4.0/8.0 as three distinct byte
levels (`pipeline_analyze_capture.py raw` checks this), i.e. nothing clamped the values to
1.0 anywhere in the post pass. A float (`FORMAT_RGBAF`) `ImageTexture` samples exactly in the
canvas under HDR 2D (no `source_color` conversion; that hint is only for sRGB-encoded 8-bit
textures). An `ImageTexture` from an RGBA8 sRGB image also works but the bytes are then used
as linear values unless a shader samples with `source_color`.

## 3. Screen-texture mipmaps with `filter_linear_mipmap` — work, but they are Gaussian blurs

What Godot 4.8 does (source `servers/rendering/renderer_rd/storage_rd/texture_storage.cpp ::
render_target_copy_to_back_buffer` → `CopyEffects::gaussian_blur`): when a visible canvas
shader has a screen sampler with mipmap filtering, the renderer copies the current screen
(480x270, before the post rect) to a mipmapped back buffer and generates each further level
with a **7-tap Gaussian blur kernel {0.214607, 0.189879, 0.131514, 0.071303}** (σ≈2 texels of
the lower level) applied recursively to the previous level. Measurements (scratch project,
480x270, 1-px white column at x=240, values are linear light read back from RGBH):

| sample | LOD 0 | LOD 1 | LOD 2 | LOD 3 | LOD 4 | LOD 5 | LOD 6 | LOD 8 |
|---|---|---|---|---|---|---|---|---|
| peak at x=240 | 1.000 | 0.104 | 0.048 | 0.024 | 0.012 | 0.006 | 0.003 | **NaN** |
| spread | 1 px | ≈±8 px | ≈±20 px | ≈±40 px | wider | wider | wider | NaN |

* HDR is preserved by the mips (a 4.0 patch remains 3.998 at LOD 1).
* LOD l stands for a Gaussian with σ ≈ 4.5 px · 2^(l-1) on the 480x270 screen — about one
  level wider than Bevy's bloom mips, so the shader maps Godot LOD l to Bevy pyramid level
  l−1.
* Regenerated from the current frame's screen every frame (moving a column updated the mips
  after 1 frame). The post rect's own output does **not** feed back into the mips (8 frames
  of black post output left the mip probes unchanged).
* **LOD 8 returns NaN** on the 480x270 screen chain on this NVIDIA/Vulkan driver; sampling it
  turned the whole bloom output NaN (black screen). `bloom_lods` is therefore capped at 7
  (`MAX_SCREEN_LOD = 7.0`) and the shader clamps the sample LOD.
* The mips blur the *unthresholded* screen, so `soft_threshold(textureLod(...))`
  (threshold-after-blur) — the "mips" mode — gives weak halos: in `--bloom-mode mips`,
  halo 3 px right of the 2.0 patch is `0.0018` (background `0.0014`), of the coloured 3.0
  patch `0.0014` (none); only the 4.0 patch (`0.0786`) and 8.0 patch (`0.2366`) glow. The
  7 LODs together also cost a Gaussian pyramid blit every frame even when bloom is off.
  **Not the default**; kept as `bloom_mode = 1` / `--bloom-mode mips` for cheap wide glow
  experiments.

## 4. Bloom: default = hybrid 13-tap (near) + screen mips (far), Bevy parameters

Bevy reference (bevy 0.20, local cargo registry `bevy_post_process-0.20.1/src/bloom/`):
13-tap downsample with Karis-average firefly limiting at mip 0, soft prefilter at mip 0
only, pyramid mips 0..7 (`max_mip_dimension 512` → `mip_count 8`), 3x3 tent upsample chain
with `compute_blend_factor`; final composite factor = intensity 0.30. Weights reaching the
image for level m: `0.30 · ∏_{j=1..m} blend_factor(j, 7)` =
`[0.3000, 0.1248, 0.0637, 0.0373, 0.0238, 0.0161, 0.0112, 0.0070]`.

The shader evaluates that sum in one pass (39 screen taps + 4 mip samples per pixel):

| Bevy level | weight | how it is computed in `post_process.gdshader` |
|---|---|---|
| 0 | 0.3000 | `bloom_level0`: 13 taps at 2-px cells, Karis average of the 5 groups, `soft_threshold` — exactly Bevy's first downsample (`bloom.wesl`) |
| 1, 2 | 0.1248, 0.0637 | `tap13_thresholded`: same 13-tap shape at 4 and 8 px spacing, every tap `soft_threshold`ed first (threshold-then-blur) |
| 3..6 | 0.0373 … 0.0112 | `soft_threshold(textureLod(screen_tex, uv, m))`: smooth Gaussian mip, no sparse-tap ghosts |

Uniforms (defaults = Bevy values, all live-tunable): `bloom_mode` 0=taps/hybrid (default),
1=mips; `bloom_intensity 0.30`; `bloom_threshold 1.02`; `bloom_threshold_softness 0.28`;
`bloom_low_frequency_boost 0.40`; `bloom_low_frequency_boost_curvature 0.55`;
`bloom_high_pass_frequency 0.90`; `bloom_max_mip 7.0`; `bloom_lods 7`; `screen_size
(480,270)`; plus `tonemap_enabled` and `exposure 1.0`.

Measured on the default capture (linear output after the full pipeline; bg = 0.0014):

| patch (16x16) | centre | halo +3 px right | halo +7 px below |
|---|---|---|---|
| 0.70 grey | 0.6597 | 0.0014 (none) | 0.0014 (none) |
| 0.95 grey | 0.8560 | 0.0021 | 0.0016 |
| 1.30 grey | 0.9297 | 0.0073 | 0.0029 |
| 2.00 grey | 0.9673 | 0.0406 | 0.0091 |
| 4.00 grey | 0.9868 | 0.1764 | 0.0455 |
| 8.00 grey | 0.9937 | 0.3833 | 0.1418 |
| (3.0,0.6,0.2) | 0.9819, 0.4182, 0.3245 | 0.0969, 0.0109, 0.0077 (warm) | 0.0421, 0.0046, 0.0033 |
| (0.3,0.6,3.0) | 0.3494, 0.4197, 0.9819 | 0.0042, 0.0150, 0.1069 (cool) | 0.0024, 0.0071, 0.0495 |

* **≤ 0.8 stays un-compressed** (only the PBR Neutral toe offset applies; see §5); the 0.70
  patch (below the soft-knee floor 1.02−0.2856 = 0.7344) contributes zero bloom; 0.95 is in
  the knee and gets a barely visible halo.
* Small features (top-right): 2x2 3.0 centre 0.9771 (halo at (250,28) 0.0058); 1-px 4.0 /
  1-px 8.0 / 3x3 2.0 tone-map as expected but their halo probes are ~background (the 16x16
  patch row above is the reliable halo test); 6x6 1.5 centre 0.9395 (halo at (292,30)
  0.0022), 6x6 1.05 0.8833, 6x6 1.30 0.9229, 6x6 0.70 0.6606 (halo == background).
* **Karis limiter matters**: without it (first version) the +3 px halos of the 2.0 / 4.0 /
  8.0 patches were 0.078 / 0.28 / 0.64 instead of 0.041 / 0.18 / 0.38 — 1.5-1.7x too hot
  relative to Bevy's first downsample, because bloom intensity is additive (not energy
  conserving). With the limiter the halos land in the range of a hand evaluation of Bevy's
  chain at the same parameters (≈0.1 for the 2.0 patch +3 px; ≈0.3-0.5 for the 8.0 patch).
* **Why the far levels use mips**: with 13-tap kernels at 16..128 px spacing every small bright
  feature produced discrete "ghost" blobs far from its source (measured +4.3/255 at (27,188)
  from the 8.0 patch 128 px away, with `bloom_lods=7`; the amplified diff showed a starfield
  around the small features). Switching levels 3..6 to the Gaussian mips removed the ghosts
  (background probe (27,188), (240,120), (240,240) now == bg within 0.004); `bloom_lods=5`
  or lower also avoids them but drops the long tail.
* Remaining approximation gaps vs Bevy (accepted for P1, tune in P3/P7 against a real Bevy
  reference capture of the Beach slice): levels 1-2 threshold per tap instead of thresholding
  only at level 0; no 3x3 tent between levels (13-tap shapes instead); coarse levels lose the
  energy of small highlights (threshold-after-blur); the 6x6 hot spots' halos are slightly
  quantised by the 13-tap pattern. A faithful chain needs multiple passes (downsample/
  upsample render targets — SubViewport ping-pong or a Rust render node); Godot's built-in 2D
  glow (`Environment.background_mode = BG_CANVAS`) applies after our post layer and would
  bloom the tonemapped output, so it is not a drop-in replacement here.

## 5. Khronos PBR Neutral tonemap — exact values

Canonical formula from
[KhronosGroup/ToneMapping/PBR_Neutral/pbrNeutral.glsl](https://github.com/KhronosGroup/ToneMapping/blob/main/PBR_Neutral/pbrNeutral.glsl)
(MIT); impl in shader `pbr_neutral()` is line-for-line the canonical one (confirmed against
Bevy 0.20 `bevy_core_pipeline/src/tonemapping.wesl :: tonemapping_pbr_neutral`, which is the
same formula with comments). Bevy applies exposure before the tonemap (`2^exposure`, default
0 → 1.0) and clamps input to ≥ 0; our `exposure` uniform multiplies linearly and defaults to
1.0. Output is linear; the engine does the sRGB transfer at the window blit.

**It is not the identity below 0.8**: `offset = x < 0.08 ? x - 6.25x² : 0.04` is subtracted
from all channels, so with min channel ≥ 0.08 the result is `in − 0.04` until the max channel
reaches 0.76 (0.8 − 0.04); from there the shoulder compresses toward 1.0 and desaturates.
Captured (default capture, linear output) vs canonical formula:

| input grey | 0.02 | 0.04 | 0.08 | 0.10 | 0.20 | 0.40 | 0.60 | 0.76 | 0.80 | 1.00 |
|---|---|---|---|---|---|---|---|---|---|---|
| captured | 0.0025 | 0.0100 | 0.0399 | 0.0600 | 0.1599 | 0.3599 | 0.5596 | 0.7197 | 0.7603 | 0.8745 |
| `in − 0.04` / toe | 0.0025 | 0.0100 | 0.0400 | 0.0600 | 0.1600 | 0.3600 | 0.5600 | 0.7200 | 0.7600 | 0.8691 (+0.0054 bloom) |

* 0.80 → 0.7603: **unchanged by the shoulder** (only the toe offset + 0.0005 linear bloom);
  0.76 → 0.7197; 1.00 → 0.8745 (0.8691 from the formula + ~0.0054 bloom).
* Colour bands (input → captured): (0.8,0.2,0.2) → (0.7607, 0.1602, 0.1602) and the
  permutations; (0.76 grey) → 0.7197; (1.0,0.5,0.2) → (0.8755, 0.4272, 0.1582) (formula
  without bloom: 0.8691, 0.4225, 0.1546); (0.9 grey) → 0.8340 (formula 0.8305 + bloom).
* Checker/line pixels: 0.85 → 0.8013, 0.90 → 0.8311, 0.02 → 0.0025, bg 0.015 → 0.0014;
  the 1-px lines/gaps and the whole checkerboard keep their exact 1-px structure (the
  analyzer checks every checker pixel and 14 line/gap positions).
* `pipeline_analyze_capture.py final` checks all of the above (40 checks) and the raw
  analyzer the HDR/linear part (15 checks).

## 6. Mouse coordinates under stretch `viewport` (verified)

`viewport.get_final_transform()` = `window.get_final_transform()` = pure translation by the
letterbox offset (scale s, offsets ox, oy): a window pixel maps to viewport (480x270) space as
`(window_px − (ox, oy)) / s`. Example, 950x1000 window → shown integer scale
min(950/480, 1000/270) = 1, content 480x270 centred → offset (235, 365):
`window (475,500) → viewport (240,135)`, `(237.5,750) → (2.5,385)`,
`(1,1) → (−234,−364)`, `(949,999) → (714,634)`.
Synthetic `InputEventMouseMotion` at those window positions were delivered to `_input` with
exactly those viewport positions (`--diag` prints "event seen in 480x270 space: true" for all
four samples; one sample can be coalesced with real pointer motion — the diag retries).
An earlier run with a 960x540 window confirmed the 2x case: offset 0, scale 2, centre
(480,270) → (240,135). So mouse/input coordinates in the game logic are in 480x270 space
without any manual conversion; the same holds for Control `_gui_input` positions.

## 7. Window scaling keys (Bevy parity) and niri

`scripts/scale_controller.gd`: `+` (Equal, Plus, KP_Add) / `-` (Minus, KP_Subtract) step the
window: s = clamp(current shown scale ± 1, 1..4), window = 480s x 270s (Bevy: Equal increments
active_scale — the fitted scale — up to 8; our cap is 4 per the scaffold brief). `0` (Digit0,
KP_0) auto-fits: s = min(screen_w/480, screen_h/270) clamped 1..4, window = 480s x 270s. The
engine's `scale_mode=integer` then fits/letterboxes that window. Default window 2x (960x540).

`--scale-test` (synthetic key events through the real `_unhandled_input` handler), run with
the window first tiled by niri to 950x1000 (shown scale 1):

```
[scale-test] start: window=(950, 1000) shown_scale=1
[scale] requested window (960, 540) (scale 2); window is now (950, 1000) -> engine shows scale 1
[scale-test] after '+' key: window=(960, 540) shown_scale=2
[scale] requested window (1920, 1080) (scale 4); window is now (960, 540) -> engine shows scale 2
[scale-test] after '0' key: window=(1920, 1080) shown_scale=4
[scale-test] restored default 2x: window=(960, 540) shown_scale=2
```

niri notes: the first window of a run is sometimes tiled (950x1000) and sometimes left at
960x540; a resize request is granted as-is here (960x540, 1920x1080), but the window can be
re-tiled by the compositor, so `ScaleController.current_scale()` deliberately derives the
scale from the actual window size (Bevy's `active_scale` is likewise the fitted scale).
Capture stays 480x270 in every case. Because key handling uses `_unhandled_input`, a focused
Control that consumes key events (a future HUD text field) would need to let these through.

## 7b. Integration sanity (lead's game scene)

The lead's `scenes/game.tscn` + `scripts/game.gd` build their own post material from
`res://shaders/post_process.gdshader` and use `post_fx.gd::apply_mode`, `scale_controller.gd`
and `capture.gd` (`parse_args` keys `capture`, `warmup`, `post`, `bloom_mode` — "taps"->0,
"mips"->1 —, `bloom_intensity`, `threshold`, `capture_gain`, `capture_linear`). A sanity run
with this scaffold's final shader
(`godot --path godot res://scenes/game.tscn -- --capture /tmp/game_check.png`) exits 0 with
no SHADER ERROR and saves a 480x270 RGBH capture (scene=beach; mean sRGB 0.43/0.50/0.42). The
transient `main.gd` parse error seen during integration (line 47, `_run_capture` not declared)
was a mid-edit state at ~17:35 while restructuring `--scale-test`; the function was restored
and `--check-only` plus the 77-check test pass on the current file.

## 8. Open issues / recommendations for later phases

1. **Bloom parity** is approximate (see §4 gaps). Compare against a real Bevy capture of the
   Beach slice with the same card/scene; if closer parity is needed, move bloom to a
   multi-pass SubViewport chain (Bevy's exact downsample/prefilter/upsample) and keep the
   tonemap in this post shader. Parameters live in `scenes/main.tscn` and `scripts/post_fx.gd`.
2. **DebandDither** (Bevy has `DebandDither::Enabled`) is not implemented. Dither has to
   happen after the sRGB encode, which the engine performs at the blit; doing it in linear
   space is nearly invisible in the darks. Options: output sRGB-encoded colours from the post
   shader and disable engine conversion for that layer, or accept the difference.
3. **Mip sampling limit**: LOD 8 of the screen chain is NaN on this driver (verified in a
   scratch project and in the scaffold: `bloom_lods=8` produced NaN → black). Capped at 7.
   Re-test on other GPUs/drivers before relying on it.
4. The shader declares `filter_linear_mipmap` on the screen texture, so Godot rebuilds the
   blur pyramid every frame whenever the post rect is visible (even in the default hybrid
   mode, which only reads 4 mips). Cost is small at 480x270; if profiling says otherwise,
   make a taps-only shader variant without the mip hint.
5. `--headless` cannot render (dummy renderer): the headless test validates settings, shader
   parsing and scene wiring only; rendering checks are the windowed captures (as in memo 07).
6. HUD must sit on a CanvasLayer above 70 so it is neither bloomed nor tonemapped.
7. Capture helper is in `scripts/capture.gd` and is meant to be reused by later phases:
   `Capture.parse_args(OS.get_cmdline_user_args())`, await warmup frames +
   `RenderingServer.frame_post_draw`, `Capture.grab(get_viewport())`,
   `Capture.save_png(img, path, gain, encode_srgb)`. Do not call `Image.save_png()` on the
   raw RGBH capture directly. `--capture-linear` yields the raw linear 8-bit data.
8. The root-viewport 480x270 behaviour depends on stretch mode `viewport`; if a later phase
   switches to `canvas_items` (or a window-resolution render), add a dedicated 480x270
   SubViewport for captures instead (the lead's initial suggestion).
