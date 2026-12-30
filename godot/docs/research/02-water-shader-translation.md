# 02 — Porting `water_pixel.wesl` (WESL/WGSL) to a Godot `canvas_item` GDShader

Status: research done by lead. Shader-language facts below were verified by compiling test
shaders with `godot --headless --path /tmp/gshader --script check.gd` on Godot 4.8.0.

## Inventory of the source shader

- `src/water_pixel.wesl`: 4278 lines; 66 functions; the `@fragment fn fragment(in: VertexOutput)`
  alone is 2567 lines (`water_pixel.wesl:1713-4279`) with many early `return vec4`.
- Bindings: `u: WaterUniforms` (15 × `vec4<f32>` fields) + 6 textures (scene sRGB, meta, sim, flow,
  sky, cloud) with samplers; only `scene_tex` is colour (in Bevy: `Rgba8UnormSrgb`).
- Textures: 8 × `textureSampleLevel(tex, sampler, uv, 0.0)` (→ `texture()`), 44 × `textureLoad(tex, ivec, 0)`
  (→ `texelFetch(tex, ivec2, 0)`), no `textureSample`, no `textureDimensions`, no `discard`.
- WGSL constructs used: `vec2/3/4<f32>`, `vec2<i32>`, `mat2x2<f32>` ×1, `let` (1305 — **all untyped**),
  `var` (123 — only 13 typed), `for` (17), `while` (6), `break` (8), `continue` (15), no `switch`,
  no local/const arrays (`array<` count = 0), no `loop {}`, no structs other than `WaterUniforms`,
  `f32()` casts 68, `i32()` casts 52, integer bit ops (`&`, `|`, `^`, `<<`, `>>` on i32),
  `select(a, b, cond)` ×225 (cond scalar bool or component-wise bool vectors), 0 modulo ops.
- Builtins used: abs, acos, asin, atan2, clamp, cos, cross, distance, dot, exp, floor, fract, length,
  max, min, mix, normalize, pow, round, sin, smoothstep, sqrt, step. No derivatives (`dpdx`/`fwidth`).
- Entry: `in.uv` (full-screen mesh UV, 0..1, top-left origin) → snaps to integer pixel
  (`px = floor(in.uv * view_size)`); returns linear HDR colour (`COLOR`).

## Verified Godot 4.8 GDShader facts (canvas_item)

Compiled OK (`/tmp/gshader/torture*.gdshader`):
- `uniform sampler2D tex : filter_nearest, repeat_disable;` + `texelFetch(tex, ivec2, 0)` + `texture(tex, uv)`.
- `uniform vec4 u[15];` uniform arrays (reported in `get_shader_uniform_list()`), indexed in shader.
- `const vec3 PAL[5] = vec3[5](...);` const arrays, indexed with a non-constant expression.
- Functions with `vec2/vec3/vec4/mat2/bool` params/returns, `mat2` multiplication, `bvec2`, `bool`,
  `int`, `float` locals, `for` with `break`/`continue`, `while`, ternary `?:`,
  `mix(a, b, bool)` and `mix(vec3, vec3, bvec3)` act as `select(a, b, cond)`,
  bitwise `& | ^ << >>` on ints, `dFdx`, `float(x)`/`int(x)` casts, `ivec2(...)`.
- `void fragment() { ... COLOR = ...; }`, `render_mode unshaded;` works.
- **Not** valid in GDShader: `precision highp float;` (parse error), a user const named `TAU`
  (built-in constant already defined — rename WGSL `SKY_TAU`/`TAU`/`PI` if present).
- Shader compile errors are printed by `godot --headless` when the shader is loaded
  (`load("res://x.gdshader")` in a `SceneTree` script) — usable as the headless shader check.

## Required translation rules (mapping used by the port)

| WGSL/WESL | Godot canvas_item GDShader |
|---|---|
| `import ...VertexOutput;` + `in.uv` | drop import; `fragment()` wrapper calls `render(UV)` |
| `struct WaterUniforms { ... }` + `u.field` | 15 separate `uniform vec4 u_<field>` (or `uniform vec4 u[15]` + `u[i]`); transpiler rewrites `u.<field>` → `u_<field>` |
| `vec2<f32>` … `vec4<f32>` | `vec2` … `vec4` |
| `vec2<i32>` | `ivec2` |
| `vec2<u32>` / `vec4<bool>` / `bvec` | (not used) `uvec2` / `bvec4` |
| `mat2x2<f32>` | `mat2` (both column-major, same constructor order) |
| `textureSampleLevel(t, s, uv, 0.0)` | `texture(t, uv)` (uniform sampler with `filter_nearest`) |
| `textureLoad(t, ivec, 0)` | `texelFetch(t, ivec2, 0)` |
| `select(a, b, c)` | `mix(a, b, c)` (verified for scalar-bool and bvec selectors) |
| `f32(x)` / `i32(x)` | `float(x)` / `int(x)` |
| `let x = e;` / `var x = e;` | `TYPE x = e;` — **type inference required** (see below) |
| `var x: T = e;` | `T x = e;` |
| `fn f(a: T, b: U) -> R` | `R f(T a, U b)` |
| `@fragment fn fragment(in) -> @location(0) vec4<f32> { ... }` | `vec4 render_pixel(vec2 UV) { ... }` + `void fragment() { COLOR = render_pixel(UV); }` |
| `//` comments | keep |
| `500.0` literals, `1e-4` | keep (GLSL accepts both; make sure no `f`/`u` suffixes; none observed) |

Additional mechanical rewrites:
- Rename identifiers that collide with GDShader builtins/keywords (`TAU`, `PI` are builtin; check
  function/local names against the Godot built-in function list — e.g. a local `step`,
  `length`, `mix` would collide; verify with the translator then compile).
- `i32(a) & 1` etc. stay as int ops.
- `0.5 + 0.5 * ...` fine. Integer division: WGSL `/` on ints truncates, GLSL same.
- Swizzles `.x/.y/.z/.w`, `.r/.g/.b/.a`, `.xy/.rgb` identical.

## Type inference for `let`/`var` (the only non-trivial mechanical step)

~94% of `let` are untyped (`let q = ...`). A small Python type-inference pass over the WGSL AST-less
token stream works because the language subset is tiny:
- literal types (int, float, bool); `vecN<T>(...)` / `ivecN` constructors;
  `f32(x)`/`i32(x)` casts; identifiers from an env of declared variables + function params;
  function calls from a signature table parsed from the file;
  builtin call return types (mostly same-as-args; comparison ops → bool/bvec; `dot/distance/length` → float; `any/all` unused);
  unary/binary operator result types (arithmetic: vec⊕scalar → vec, etc.; comparisons → bool/bvec; `&&`/`||` → bool);
  swizzle: single component → element type, multi → vecN of same element type;
  texture functions → `vec4`; indexing `x[i]` on vecN → element type;
  `condition ? a : b` → type of a/b (not used in WGSL — use if/else per source).
- Every expression in the source is already well-typed WGSL, so a first-match inference is reliable;
  emit `"TYPE name = ...;"`. Anything unresolved should fail the translator loudly and be hand-fixed.

## Recommended approach

1. Write `godot/tools/wesl_to_gdshader.py` (pure-Python, no deps): tokenizes WGSL, parses top-level
   `fn` / `struct` / `const`, runs type inference per function, emits a `canvas_item` shader with:
   - `shader_type canvas_item; render_mode unshaded;`
   - `uniform vec4 u_<field>` for the 15 WaterUniforms fields (plus `u_all[15]` not needed),
   - `uniform sampler2D scene_tex : source_color, filter_nearest, repeat_disable;` and non-color samplers for meta/sim/flow/sky/cloud,
   - helpers in original order, then `vec4 render_pixel(vec2 UV)` (body of `fragment` with `in.uv` → `UV`),
   - `void fragment() { COLOR = render_pixel(UV); }`.
2. Compile with the headless check; fix diagnostics by hand if any remain.
3. Review the generated file for reserved-name collisions and `texture()`/`texelFetch()` swap.
4. Keep the original `.wesl` as the reference; add a CI/headless test that loads the shader.

Effort estimate: translator 400–600 lines Python + fixes — one focused work block, low design risk.
The truly risky part is not the language translation; it is the **pixel pipeline around it**
(HDR, `source_color`, texture filtering, UV orientation, `view_size` uniforms) — see memo 01.

## Functions ranked by translation risk

1. `fragment` (2567 lines, 1305 lets) — bulk type inference + early returns → helper function (mechanical).
2. `reflect_shoreline_art`, `sky_reflect`, `sample_water_bed`, `cenote_waterfall_box` — long, many
   `textureLoad`/`select`, but plain arithmetic.
3. `sky_direction` / `reflected_sky` — long FBM loops, `pow`, fine.
4. World-only branches (`is_world` / `scene_mode == 6`, smooth terrain) — keep the code (same shader),
   even if the Beach slice fixes `scene_mode = 2`.

## Open items

- Exact render-target sampling in Godot HDR 2D: `scene_tex` must carry `source_color`; verify
  that `scene_tex` sRGB decode matches Bevy's `Rgba8UnormSrgb` sampling (should).
- Keep the mirrored sky functions (`sky_hash21`, `sky_vnoise`, `sky_fbm`, `sky_cumulus_density`,
  `sky_direction`) byte-identical between the water shader and the sky-pass shader (as in Bevy).
