#!/usr/bin/env python3
"""wesl_to_gdshader.py -- translate the game's WGSL/WESL shaders into Godot 4.8
canvas_item GDShader files.

Usage:
    python3 godot/tools/wesl_to_gdshader.py <src.wesl> <dst.gdshader> --shader <name>
    python3 godot/tools/wesl_to_gdshader.py --all              # regenerate all 18 shaders
    python3 godot/tools/wesl_to_gdshader.py --all --check --quiet   # CI: exit 1 if any output is stale (writes nothing)
    python3 godot/tools/wesl_to_gdshader.py --shader water     # regenerate just one (default src/dst paths)
    python3 godot/tools/wesl_to_gdshader.py --shader world_water   # open-world water (src/smooth_terrain/shaders/)

What it does
------------
* Tokenises and parses the WGSL subset used by src/{water_pixel,sky_pass,world_shader,
  world_shadow_mask,night_tint}.wesl and src/smooth_terrain/shaders/*.wesl: top-level
  fn / struct / const / var<...> bindings, statements (let/var/if/else/for/while/break/
  continue/return/discard), expressions.  A path-qualified call `mod::fn(...)` is parsed
  so Bevy's `sprite_fn::sample_final_color(...)` can be mapped (see below).
* Runs a small type-inference pass so every untyped `let x = ...` / `var x = ...` becomes
  an explicitly typed Godot local (`float x = ...;`, `vec3 x = ...;`).
* Flattens each `uniform` struct into uniforms: the primary buffer `u` becomes
  `uniform <type> u_<field>`, any further uniform buffer `<name>` (world_water has
  `wake_trail` and `weather`) becomes `<name>_<field>`; fields keep the exact field order
  of the Rust struct (see SHADERS[...]["uniform_defaults"]).  `array<T,N>` fields become
  `uniform T name[N];` (Godot reports those as TYPE_ARRAY).
* Collapses WGSL (texture, sampler) pairs into `uniform sampler2D <texture_name> : hints`.
* Renames WGSL names that collide with Godot shader built-ins / keywords (e.g. a local
  called `step`, `mix`, `length`, `PI`, `TAU`, `sample`) to `<name>_w`, and de-duplicates
  locals that would shadow each other / shadow globals (`x` -> `x_2`, ...).  Every rename
  is printed to stderr so it can be reviewed.
* Rewrites the `@fragment fn fragment(in: VertexOutput)` entry into a helper
  `vec4 render_pixel(vec2 uv_in)` (the body is kept verbatim; `in.uv` -> `uv_in`) plus a
  wrapper `void fragment() { COLOR = render_pixel(UV); }`.  The parameter is NOT called
  `UV`: Godot rejects a function parameter with a built-in's name ("Redefinition of 'UV'").
  If the source reads `in.world_position` the shader gets a `varying vec4 v_world_position`
  filled in `vertex()` from `MODEL_MATRIX * vec4(VERTEX, 0, 1)` with the Y axis flipped
  (Godot canvas Y-down -> Bevy world Y-up, so the shaders' `-in.world_position.y` yields
  screen Y-down px).  If the source calls Bevy's
  `sprite_fn::sample_final_color(uv, in.instance_index)` the helper gets an extra
  `vec4 in_color` parameter fed by the fragment's incoming `COLOR` (vertex modulate *
  TEXTURE sample at UV) and the wrapper becomes `render_pixel(UV, COLOR)`.
* Emits `shader_type canvas_item; render_mode unshaded;` and the uniform declarations
  with the per-shader defaults / sampler hints from SHADERS below.

Source-level rewrites (mechanical, semantics preserving)
--------------------------------------------------------
    vecN<f32> -> vecN        vecN<i32> -> ivecN       vecN<u32> -> uvecN   vecN<bool> -> bvecN
    mat2x2<f32> -> mat2      array<T,N> -> T[N] (ctor T[N](...))          f32(x) -> float(x)
    i32(x) -> int(x)         u32(x) -> uint(x)        textureSampleLevel(t,s,uv,0) -> texture(t,uv)
    textureSample(t,s,uv) -> texture(t,uv)            textureLoad(t,c,0) -> texelFetch(t,c,0)
    select(a,b,cond) -> ((cond) ? (b) : (a))  for scalar-bool cond
    select(a,b,cond) -> mix(a,b,cond)         for bvec cond (component-wise)
    atan2(y,x) -> atan(y,x)   inverseSqrt -> inversesqrt   TAU/PI -> SKY_TAU/SKY_PI (source already does)
The Godot 4.8 facts behind these rules were verified headless; see
godot/docs/research/02b-shader-port-notes.md.  In particular `mix(vec3,vec3,bool)` does
NOT compile in Godot 4.8 (the memo 02 note saying it does is wrong), and `atan2` does not
exist -- both are handled here.

The generated shaders must still be compile-checked:
    godot --headless --path godot --script tests/check_shaders.gd
"""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Optional


class WeslError(Exception):
    pass


def fail(msg: str, line: Optional[int] = None):
    if line is not None:
        raise WeslError(f"line {line}: {msg}")
    raise WeslError(msg)


# ============================================================================
# Per-shader configuration
# ============================================================================
# texture hints: `source_color` tells Godot to sRGB-decode the texture to linear when a
# linear (HDR 2D) canvas pipeline samples it.  Use it only for textures whose *stored
# bytes* are sRGB-encoded: Image/ImageTexture assets such as the terrain canvas
# (`scene_tex`) and the cloud atlas PNG (`cloud_tex`), which mirror Bevy's
# Rgba8UnormSrgb Image assets.
#   * Do NOT use it on data textures (Bevy Rgba8Unorm: meta/sim/flow/world/cloud-shadow/
#     shadow-mask) -- they hold raw linear values.
#   * Do NOT use it on SubViewport textures fed by these ported shaders (`sky_tex`):
#     measured on Godot 4.8 -- an LDR SubViewport stores the shader's linear COLOR raw
#     (a shader writing 0.5 reads back 0.4978), and sampling that ViewportTexture with
#     `source_color` from an HDR 2D parent sRGB-decodes it (0.5 -> 0.212, too dark).
#     An HDR SubViewport (`use_hdr_2d = true`) stores RGBA16F linear and the hint is a
#     no-op.  So sky_tex is sampled raw (linear) in both configurations: no source_color.
# filter/repeat mirror the Bevy ImageSamplerDescriptor for that texture.

SHADERS: dict[str, dict] = {
    "water": {
        "source": "src/water_pixel.wesl",
        "output": "godot/shaders/water_pixel.gdshader",
        "output_name": "water_pixel.gdshader",
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # Rgba8UnormSrgb, nearest, clamp  (terrain/land canvas)
            "scene_tex": "source_color, filter_nearest, repeat_disable",
            # Rgba8Unorm data, nearest, clamp
            "meta_tex": "filter_nearest, repeat_disable",
            "sim_tex": "filter_nearest, repeat_disable",
            "flow_tex": "filter_nearest, repeat_disable",
            # sky target (sky_pass mode 0): linear values written by sky_pass.gdshader, mag/min
            # Linear, Repeat U / Clamp V in Bevy (make_sky_target_image).  Sampled raw: see the
            # note above (source_color would sRGB-decode the already-linear SubViewport texture).
            "sky_tex": "filter_linear, repeat_enable",
            # cloud atlas PNG: Rgba8UnormSrgb, nearest, clamp (in the open-world build this binding
            # is swapped for the planar-reflection target, also Rgba8UnormSrgb nearest)
            "cloud_tex": "source_color, filter_nearest, repeat_disable",
        },
        "texture_notes": {
            "cloud_tex": "unused legacy cloud atlas in fixed scenes; planar silhouette-reflection target in the world build",
        },
        # Defaults = src/water.rs setup_water_scene() for the default startup scene (Beach, mode 2),
        # see docs/research/02b-shader-port-notes.md.  GDScript overwrites all of them every frame.
        "uniform_defaults": {
            "time_and_params": [0.0, 0.64, 1.95, 1.0],
            "visual_params": [0.042, 0.44, 0.36, 1.0],
            "ambient_and_grid": [0.085, 1.0, 480.0, 270.0],
            "cenote_bounds": [392.0, 142.0, 34.0, 17.0],
            "waterfall": [314.0, 18.0, 57.0, 16.0],
            "char_info": [0.0, 0.0, 0.0, 0.0],
            "char_anim": [0.0, 0.0, 0.0, 0.0],
            "sun_info": [0.0, 1.0, 0.0, 1.0],
            "flow_params": [2.0, 32.0, 0.85, 672.0],
            "sky_params": [1.0, 0.78, 0.44, 1.0],
            "sky_rot": [1.0, 0.0, 0.0, 0.0],
            "sky_mood": [1.0, 0.0, 0.0, 0.53],
            "sky_wind": [7.0, 2.5, 0.0, 0.0],
            "world_origin": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "sky": {
        "source": "src/sky_pass.wesl",
        "output": "godot/shaders/sky_pass.gdshader",
        "output_name": "sky_pass.gdshader",
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # cloud atlas PNG Rgba8UnormSrgb nearest clamp; not sampled by the shader body
            "cloud_tex": "source_color, filter_nearest, repeat_disable",
        },
        "texture_notes": {
            "cloud_tex": "unused by the shader body; kept so binding slots match src/sky_pass.rs",
        },
        # Defaults = Rust `impl Default for SkyPassUniforms` (src/sky_pass.rs)
        "uniform_defaults": {
            "time_and_mode": [0.0, 0.0, 512.0, 256.0],
            "sun_dir": [0.0, 1.0, 0.0, 1.0],
            "moon_dir": [0.0, -1.0, 0.0, 0.0],
            "light_dir": [0.0, 1.0, 0.0, 1.0],
            "cloud_params": [0.46, 1.0, 7.0, 2.5],
            "mood": [1.0, 0.0, 0.0, 0.0],
            "map_params": [480.0, 270.0, 0.64, 0.0],
            "map_origin": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "world": {
        "source": "src/world_shader.wesl",
        "output": "godot/shaders/world_shader.gdshader",
        "output_name": "world_shader.gdshader",
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # world_tex: Rgba8Unorm data (height_px, gloss, kind_code, canopy), nearest clamp
            "world_tex": "filter_nearest, repeat_disable",
            # sky target (sky_pass mode 0): linear values, Linear filter, Repeat U / Clamp V in
            # Bevy; sampled raw (no source_color) -- see the note at the top of the file
            "sky_tex": "filter_linear, repeat_enable",
            # cloud-shadow target Rgba8Unorm data; Linear filter in Bevy
            "cloud_shadow_tex": "filter_linear, repeat_disable",
            # world shadow mask target Rgba8Unorm data; Linear filter in Bevy
            "shadow_mask_tex": "filter_linear, repeat_disable",
        },
        # Defaults = Rust `impl Default for WorldFxUniforms` (src/world_fx.rs)
        "uniform_defaults": {
            "time_and_screen": [0.0, 480.0, 270.0, 0.64],
            "sun_dir": [0.0, 1.0, 0.0, 0.0],
            "sky_rot": [1.0, 0.0, 0.0, 0.0],
            "pond_bounds": [240.0, 152.0, 104.0, 48.0],
            "fx_strength": [0.0, 0.0, 0.0, 0.0],
            "fx_light": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "mask": {
        "source": "src/world_shadow_mask.wesl",
        "output": "godot/shaders/world_shadow_mask.gdshader",
        "output_name": "world_shadow_mask.gdshader",
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # world_tex: Rgba8Unorm data, nearest clamp
            "world_tex": "filter_nearest, repeat_disable",
        },
        # Defaults = Rust `impl Default for WorldShadowMaskUniforms` (src/world_fx.rs)
        "uniform_defaults": {
            "time_and_screen": [0.0, 480.0, 270.0, 0.64],
            "light_dir": [0.0, 1.0, 0.0, 1.0],
            "params": [24.0, 0.0, 0.0, 0.0],
            "player_info": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "night": {
        "source": "src/night_tint.wesl",
        "output": "godot/shaders/night_tint.gdshader",
        "output_name": "night_tint.gdshader",
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {},
        # Defaults = Rust `impl Default for NightTintUniforms` (src/sky_pass.rs)
        "uniform_defaults": {
            "mood": [0.0, 0.0, 0.0, 0.0],
        },
    },
    # ---- smooth_terrain overlays (docs/research/09c-world-shaders.md) ----------------
    # All 13 come from src/smooth_terrain/shaders/*.wesl and are written to
    # godot/shaders/world_<stem>.gdshader (world_water keeps its name).  They are
    # fragment-only Mesh2d quads/sprites: UV 0..1; `in.world_position` maps to the
    # varying described above.  render_mode carries the Bevy material's blend state:
    #   * Bevy Multiply (Dst, Zero)      -> `blend_mul` (Godot: DST_COLOR, ZERO)
    #   * Bevy premultiplied (One, 1-A)  -> `blend_premul_alpha`
    #   * Bevy Max                       -> no Godot canvas_item blend mode; sprite_shadow
    #     uses `blend_add` as the closest emulation (see doc: overlaps are not exact)
    #   * straight alpha / opaque        -> default `blend_mix` / `blend_disabled`
    "atmosphere": {
        "source": "src/smooth_terrain/shaders/atmosphere.wesl",
        "output": "godot/shaders/world_atmosphere.gdshader",
        "output_name": "world_atmosphere.gdshader",
        # both passes work with straight alpha: pass 0 returns (straight colour, total_a),
        # pass 1 returns (additive colour, 1.0) = pure additive under blend_mix
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # cloud-shadow map: Rgba8Unorm data, nearest, clamp (sky.rs)
            "cloud_shadow_tex": "filter_nearest, repeat_disable",
        },
        # AtmosphereUniforms derives Default => all zero (every effect off / invisible)
        "uniform_defaults": {
            "time_and_screen": [0.0, 0.0, 0.0, 0.0],
            "light_dir": [0.0, 0.0, 0.0, 0.0],
            "cloud_params": [0.0, 0.0, 0.0, 0.0],
            "mood_and_pass": [0.0, 0.0, 0.0, 0.0],
            "fx_flags": [0.0, 0.0, 0.0, 0.0],
            "bonfire": [0.0, 0.0, 0.0, 0.0],
            "lights_a": [0.0, 0.0, 0.0, 0.0],
            "lights_b": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "cloud_shadow": {
        "source": "src/smooth_terrain/shaders/cloud_shadow.wesl",
        "output": "godot/shaders/world_cloud_shadow.gdshader",
        "output_name": "world_cloud_shadow.gdshader",
        "render_mode": "unshaded, blend_mul",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # cloud-shadow map: Rgba8Unorm data, nearest, clamp
            "cloud_shadow_tex": "filter_nearest, repeat_disable",
        },
        # CloudShadowUniforms derives Default => all zero (params.x = 0 disables)
        "uniform_defaults": {
            "params": [0.0, 0.0, 0.0, 0.0],
            "view_info": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "foliage_sway": {
        "source": "src/smooth_terrain/shaders/foliage_sway.wesl",
        "output": "godot/shaders/world_foliage_sway.gdshader",
        "output_name": "world_foliage_sway.gdshader",
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # prop sprite: Rgba8UnormSrgb, nearest (ImagePlugin::default_nearest), clamp
            "sprite_tex": "source_color, filter_nearest, repeat_disable",
            # relief elevation view: Rgba8Unorm data (R = elevation px), nearest, clamp
            "occlusion_tex": "filter_nearest, repeat_disable",
            # baked rock-shading data: Rgba8Unorm (RG normal xy, B bias, A tone), nearest
            "rock_data_tex": "filter_nearest, repeat_disable",
        },
        # FoliageUniforms derives Default => all zero.  rock_ramp is [Vec4; 8] => a uniform
        # array (no initializer support in GDShader; GDScript sets it per prop).
        "uniform_defaults": {
            "time_and_wind": [0.0, 0.0, 0.0, 0.0],
            "sway_params": [0.0, 0.0, 0.0, 0.0],
            "size_info": [0.0, 0.0, 0.0, 0.0],
            "player_push": [0.0, 0.0, 0.0, 0.0],
            "light_dir": [0.0, 0.0, 0.0, 0.0],
            "fx_flags": [0.0, 0.0, 0.0, 0.0],
            "tint": [0.0, 0.0, 0.0, 0.0],
            "point_light": [0.0, 0.0, 0.0, 0.0],
            "point_color": [0.0, 0.0, 0.0, 0.0],
            "occlusion_view": [0.0, 0.0, 0.0, 0.0],
            "occlusion_params": [0.0, 0.0, 0.0, 0.0],
            "layer_info": [0.0, 0.0, 0.0, 0.0],
            "rock_info": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "player_occlusion": {
        "source": "src/smooth_terrain/shaders/player_occlusion.wesl",
        "output": "godot/shaders/world_player_occlusion.gdshader",
        "output_name": "world_player_occlusion.gdshader",
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # relief elevation view: Rgba8Unorm data, nearest, clamp
            "occlusion_tex": "filter_nearest, repeat_disable",
        },
        # Rust Default is all zero; create_player_occlusion_mats() initialises the body
        # material with anchor = (0, TERRAIN_OCCLUSION_BIAS_PX = 1, 0, 0).  The contact
        # shadow material sets anchor.w = 1 (decal mode).
        "uniform_defaults": {
            "view_rect": [0.0, 0.0, 0.0, 0.0],
            "anchor": [0.0, 1.0, 0.0, 0.0],
            "ground": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "shadow_composite": {
        "source": "src/smooth_terrain/shaders/shadow_composite.wesl",
        "output": "godot/shaders/world_shadow_composite.gdshader",
        "output_name": "world_shadow_composite.gdshader",
        "render_mode": "unshaded, blend_mul",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # shadow mask target: Rgba8Unorm (R cast, G contact), nearest, clamp
            "shadow_mask_tex": "filter_nearest, repeat_disable",
            # relief mask target: Rgba8Unorm (R coverage), nearest, clamp
            "relief_mask_tex": "filter_nearest, repeat_disable",
        },
        # ShadowCompositeUniforms derives Default => all zero (shadow_params.x = 0 = off)
        "uniform_defaults": {
            "shadow_params": [0.0, 0.0, 0.0, 0.0],
            "view_info": [0.0, 0.0, 0.0, 0.0],
            "shadow_tint": [0.0, 0.0, 0.0, 0.0],
            "relief_rect": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "sprite_reflection": {
        "source": "src/smooth_terrain/shaders/sprite_reflection.wesl",
        "output": "godot/shaders/world_sprite_reflection.gdshader",
        "output_name": "world_sprite_reflection.gdshader",
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # prop sprite: Rgba8UnormSrgb, nearest, clamp
            "sprite_tex": "source_color, filter_nearest, repeat_disable",
        },
        # SpriteReflectionUniforms derives Default => all zero (sway_meta.w = 0 discards)
        "uniform_defaults": {
            "sway_info": [0.0, 0.0, 0.0, 0.0],
            "sway_meta": [0.0, 0.0, 0.0, 0.0],
            "size_info": [0.0, 0.0, 0.0, 0.0],
            "refl_params": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "sprite_shadow": {
        "source": "src/smooth_terrain/shaders/sprite_shadow.wesl",
        "output": "godot/shaders/world_sprite_shadow.gdshader",
        "output_name": "world_sprite_shadow.gdshader",
        # Bevy uses BlendOperation::Max for the union mask target.  Godot canvas_item has no
        # max blend; blend_add into an Rgba8 target saturates at 1 and is the closest
        # emulation (overlapping partial emitters can sum above max - see 09c doc).
        "render_mode": "unshaded, blend_add",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # prop sprite or rock cast mask: Rgba8UnormSrgb, nearest, clamp
            "sprite_tex": "source_color, filter_nearest, repeat_disable",
        },
        # SpriteShadowUniforms derives Default => all zero (shadow_params.x = 0 discards)
        "uniform_defaults": {
            "shadow_params": [0.0, 0.0, 0.0, 0.0],
            "light_dir": [0.0, 0.0, 0.0, 0.0],
            "size_info": [0.0, 0.0, 0.0, 0.0],
            "anchor_info": [0.0, 0.0, 0.0, 0.0],
            "sway_info": [0.0, 0.0, 0.0, 0.0],
            "sway_meta": [0.0, 0.0, 0.0, 0.0],
            "shadow_color": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "terrain_relief_mask": {
        "source": "src/smooth_terrain/shaders/terrain_relief_mask.wesl",
        "output": "godot/shaders/world_terrain_relief_mask.gdshader",
        "output_name": "world_terrain_relief_mask.gdshader",
        # Bevy ReliefMaskMaterial alpha_mode = Opaque
        "render_mode": "unshaded, blend_disabled",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # relief elevation data: Rgba8Unorm (R = elevation px), nearest, clamp
            "world_tex": "filter_nearest, repeat_disable",
        },
        # ReliefMaskUniforms derives Default => all zero (light_strength 0 => empty mask)
        "uniform_defaults": {
            "time_and_screen": [0.0, 0.0, 0.0, 0.0],
            "light_dir": [0.0, 0.0, 0.0, 0.0],
            "params": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "terrain_relief": {
        "source": "src/smooth_terrain/shaders/terrain_relief.wesl",
        "output": "godot/shaders/world_terrain_relief.gdshader",
        "output_name": "world_terrain_relief.gdshader",
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # relief elevation view: Rgba8Unorm (R elevation, B kind, A elevated), nearest
            "world_tex": "filter_nearest, repeat_disable",
            # shadow mask target: Rgba8Unorm, nearest, clamp
            "shadow_mask_tex": "filter_nearest, repeat_disable",
        },
        # ReliefUniforms derives Default => all zero (params.x = 0 discards)
        "uniform_defaults": {
            "time_and_screen": [0.0, 0.0, 0.0, 0.0],
            "sun_dir": [0.0, 0.0, 0.0, 0.0],
            "mood": [0.0, 0.0, 0.0, 0.0],
            "fx_strength": [0.0, 0.0, 0.0, 0.0],
            "params": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "weather_flash": {
        "source": "src/smooth_terrain/shaders/weather_flash.wesl",
        "output": "godot/shaders/world_weather_flash.gdshader",
        "output_name": "world_weather_flash.gdshader",
        "render_mode": "unshaded, blend_mul",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {},
        # WeatherFlashUniforms derives Default => all zero (factor 1.0)
        "uniform_defaults": {
            "flash": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "weather_ground": {
        "source": "src/smooth_terrain/shaders/weather_ground.wesl",
        "output": "godot/shaders/world_weather_ground.gdshader",
        "output_name": "world_weather_ground.gdshader",
        "render_mode": "unshaded, blend_premul_alpha",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {},
        # WeatherGroundUniforms derives Default => all zero (weather all 0 => transparent)
        "uniform_defaults": {
            "time_view": [0.0, 0.0, 0.0, 0.0],
            "weather": [0.0, 0.0, 0.0, 0.0],
            "mood": [0.0, 0.0, 0.0, 0.0],
            "wind": [0.0, 0.0, 0.0, 0.0],
        },
    },
    "weather_overlay": {
        "source": "src/smooth_terrain/shaders/weather_overlay.wesl",
        "output": "godot/shaders/world_weather_overlay.gdshader",
        "output_name": "world_weather_overlay.gdshader",
        "render_mode": "unshaded, blend_premul_alpha",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {},
        # WeatherOverlayUniforms has a custom Default impl (weather.rs)
        "uniform_defaults": {
            "time_view": [0.0, 480.0, 270.0, 1.0],
            "precip": [0.0, 0.0, 0.0, 0.0],
            "air": [0.0, 0.0, 7.0, 2.5],
            "surface": [0.0, 0.0, 0.0, 0.0],
            "lightning": [0.0, 0.0, 0.0, 0.0],
            "mood_pass": [1.0, 0.0, 0.0, 1.0],
            "fog_tint": [199.0, 213.0, 212.0, 0.0],
            "leaf_a": [250.0, 246.0, 232.0, 0.0],
            "leaf_b": [244.0, 196.0, 208.0, 0.0],
        },
    },
    "world_water": {
        "source": "src/smooth_terrain/shaders/world_water.wesl",
        "output": "godot/shaders/world_water.gdshader",
        "output_name": "world_water.gdshader",
        "render_mode": "unshaded",
        "uv_param": "uv_in",
        "helper": "render_pixel",
        "textures": {
            # Rgba8UnormSrgb, nearest, clamp (bed/terrain colours)
            "scene_tex": "source_color, filter_nearest, repeat_disable",
            # Rgba8Unorm data, nearest, clamp
            "meta_tex": "filter_nearest, repeat_disable",
            # Rgba8Unorm data (half-res 240x135 at 480x270), nearest, clamp
            "sim_tex": "filter_nearest, repeat_disable",
            # Rgba8Unorm data, nearest, clamp
            "flow_tex": "filter_nearest, repeat_disable",
            # sky target (sky_pass mode 0): linear values, Linear filter, Repeat U / Clamp V
            "sky_tex": "filter_linear, repeat_enable",
            # planar sprite-reflection target (Rgba8UnormSrgb in Bevy, nearest, clamp);
            # rendered by our own linear canvas pass in Godot => sampled raw (no source_color)
            "cloud_tex": "filter_nearest, repeat_disable",
        },
        "texture_notes": {
            "sky_tex": "sky_pass mode 0 equirect (linear values, 512x256); no source_color",
            "cloud_tex": "renamed binding: planar sprite-reflection target in the open world (384x64 cloud atlas is unused here)",
        },
        # Defaults = initial WorldWaterMaterial in WorldWater::new() (water_world.rs), which
        # uses WaterConfig::default() + world_water overrides.  flow_params.w = seed & 0x3FF.
        "uniform_defaults": {
            "time_and_params": [0.0, 0.64, 1.95, 1.0],
            "visual_params": [0.042, 0.44, 0.36, 1.0],
            "ambient_and_grid": [0.085, 1.0, 480.0, 270.0],
            "cenote_bounds": [240.0, 135.0, 240.0, 135.0],
            "waterfall": [0.0, 0.0, 0.0, 0.0],
            "char_info": [0.0, 0.0, 0.0, 0.0],
            "char_anim": [0.0, 0.0, 0.0, 0.0],
            "sun_info": [0.0, 1.0, 0.0, 1.0],
            "flow_params": [6.0, 32.0, 0.85, 0.0],
            "sky_params": [1.0, 0.62, 0.55, 1.0],
            "sky_rot": [1.0, 0.0, 1.0, 0.0],
            "sky_mood": [1.0, 0.0, 0.0, 0.53],
            "sky_wind": [7.0, 2.5, 0.0, 0.0],
            "world_origin": [0.0, 0.0, 0.0, 0.0],
            # extra uniform buffers (binding 13/14): prefixed <buffer>_<field>
            "wake_trail.points": None,  # uniform array vec4[14], no initializer
            "weather.params": [0.0, 0.0, 7.0, 2.5],
        },
    },
}

# Shaders regenerated by `--all` (existing five first, then the smooth_terrain overlays).
ALL_SHADERS = (
    "water", "sky", "world", "mask", "night",
    "atmosphere", "cloud_shadow", "foliage_sway", "player_occlusion",
    "shadow_composite", "sprite_reflection", "sprite_shadow",
    "terrain_relief_mask", "terrain_relief", "weather_flash", "weather_ground",
    "weather_overlay", "world_water",
)


# ============================================================================
# Godot/GLSL names a user identifier must not collide with
# ============================================================================

GD_KEYWORDS = """
shader_type render_mode uniform varying const struct precision highp mediump lowp in out inout
flat smooth discard return if else for while do switch case default break continue
true false void bool int uint float double half fixed unsigned superp input output
filter sample packed resource patch subroutine common partition active asm class union enum
typedef template this goto inline noinline volatile public static extern external interface
long short namespace using cast sizeof attribute layout centroid invariant
group_uniforms global instance buffer
""".split()

GD_TYPES = """
vec2 vec3 vec4 ivec2 ivec3 ivec4 uvec2 uvec3 uvec4 bvec2 bvec3 bvec4
mat2 mat3 mat4 mat2x2 mat2x3 mat2x4 mat3x2 mat3x3 mat3x4 mat4x2 mat4x3 mat4x4
hvec2 hvec3 hvec4 dvec2 dvec3 dvec4 fvec2 fvec3 fvec4
sampler1D sampler2D sampler3D samplerCube sampler2DArray sampler2DArrayShadow sampler2DShadow
isampler2D isampler3D usampler2D usampler3D samplerExternalOES
""".split()

GD_BUILTIN_FUNCS = """
radians degrees sin cos tan asin acos atan sinh cosh tanh asinh acosh atanh
pow exp log exp2 log2 sqrt inversesqrt abs sign floor round roundeven trunc ceil fract mod modf
min max clamp mix step smoothstep isnan isinf nan
floatBitsToInt floatBitsToUint intBitsToFloat uintBitsToFloat
fma fmod length distance dot cross normalize faceforward reflect refract
transpose inverse determinant dFdx dFdy fwidth dFdxFine dFdyFine dFdxCoarse dFdyCoarse fwidthFine fwidthCoarse
texture textureLod textureProj textureGrad textureQueryLod textureSize textureQueryLevels textureSamples
texelFetch texelFetchOffset textureProjLod textureLodOffset textureGradOffset textureProjGrad textureOffset
atomicAdd atomicMin atomicMax atomicAnd atomicOr atomicXor atomicExchange atomicCompSwap
barrier memoryBarrier bitfieldExtract bitfieldInsert bitfieldReverse bitCount findLSB findMSB
imulExtended umulExtended packUnorm2x16 packSnorm2x16 packUnorm4x8 packSnorm4x8
unpackUnorm2x16 unpackSnorm2x16 unpackUnorm4x8 unpackSnorm4x8 packHalf2x16 unpackHalf2x16 outerProduct
""".split()

GD_BUILTIN_VARS = """
PI TAU E UV UV2 COLOR TEXTURE TEXTURE_PIXEL_SIZE SCREEN_UV SCREEN_PIXEL_SIZE
VERTEX NORMAL TANGENT BINORMAL FRAGCOORD POINT_COORD TIME POSITION
MODEL_MATRIX VIEW_MATRIX INV_VIEW_MATRIX PROJECTION_MATRIX INV_PROJECTION_MATRIX
MODELVIEW_MATRIX MODELVIEW_NORMAL_MATRIX CANVAS_MATRIX SCREEN_MATRIX
ALBEDO ALPHA EMISSION METALLIC ROUGHNESS SPECULAR SPECULAR_SHININESS RIM RIM_TINT
CLEARCOAT CLEARCOAT_ROUGHNESS ANISOTROPY ANISOTROPY_FLOW SSS_STRENGTH BACKLIGHT
NORMAL_MAP NORMAL_MAP_DEPTH DEPTH FOG BONE_IDX BONE_WEIGHT
LIGHT LIGHT_COLOR LIGHT_POSITION LIGHT_DIRECTION LIGHT_ENERGY LIGHT_IS_DIRECTIONAL ATTENUATION LIGHT_VERTEX
EYE_OFFSET RADIANCE SCREEN_TEXTURE DEPTH_TEXTURE
CAMERA_POSITION_WORLD CAMERA_DIRECTION_WORLD CAMERA_VISIBLE_LAYERS NODE_POSITION_WORLD NODE_POSITION_VIEW
VIEW VIEW_INDEX VIEW_MONO_LEFT VIEW_RIGHT
""".split()

# Built-in names that cannot be used as a parameter/variable/function name in Godot.
RESERVED: set[str] = (
    set(GD_KEYWORDS)
    | set(GD_TYPES)
    | set(GD_BUILTIN_FUNCS)
    | set(GD_BUILTIN_VARS)
    | {
        "fragment",
        "vertex",
        "render_pixel",
        "vertex_out",
        "CANVAS_ITEM",
        "source_color",
    }
)

# WGSL built-in function -> Godot function name
BUILTIN_MAP = {
    "atan2": "atan",
    "inverseSqrt": "inversesqrt",
    "fract": "fract",
    "round": "round",
    "distance": "distance",
    "length": "length",
    "normalize": "normalize",
    "reflect": "reflect",
    "refract": "refract",
}

UNARY_MATH = set("""
radians degrees sin cos tan asin acos atan sinh cosh tanh asinh acosh atanh
exp exp2 log log2 sqrt inverseSqrt abs sign floor round trunc ceil fract normalize
""".split())
BINARY_SAME_ARG0 = {"min", "max", "clamp", "mix", "pow", "atan2", "fma", "faceForward", "reflect", "refract"}

# ============================================================================
# Lexer
# ============================================================================

OPS = [
    "<<=", ">>=",
    "->", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>", "::",
    "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "++", "--",
    "+", "-", "*", "/", "%", "&", "|", "^", "~", "!", "<", ">", "=", "?", ":",
    ";", ",", ".", "(", ")", "{", "}", "[", "]", "@",
]
OPS.sort(key=len, reverse=True)

NUMBER_RE = re.compile(r"0[xX][0-9a-fA-F]+|(?:\d+\.\d*|\.\d+|\d+)(?:[eE][+-]?\d+)?[fFhHiIuU]?")


@dataclass
class Token:
    kind: str  # 'ident' | 'number' | 'op' | 'eof'
    value: str
    line: int
    leading: list = field(default_factory=list)  # list[(comment_text, line)]


def tokenize(src: str) -> list[Token]:
    tokens: list[Token] = []
    pending: list = []
    i, n, line = 0, len(src), 1
    while i < n:
        c = src[i]
        if c == "\n":
            line += 1
            i += 1
            continue
        if c in " \t\r":
            i += 1
            continue
        if src.startswith("//", i):
            j = src.find("\n", i)
            if j == -1:
                j = n
            pending.append((src[i + 2:j].rstrip(), line))
            i = j
            continue
        if src.startswith("/*", i):
            j = src.find("*/", i + 2)
            if j == -1:
                fail("unterminated block comment", line)
            body = src[i + 2:j]
            for k, part in enumerate(body.split("\n")):
                pending.append((part.strip(), line + k))
            line += body.count("\n")
            i = j + 2
            continue
        if c.isalpha() or c == "_":
            j = i + 1
            while j < n and (src[j].isalnum() or src[j] == "_"):
                j += 1
            tokens.append(Token("ident", src[i:j], line, pending))
            pending = []
            i = j
            continue
        if c.isdigit() or (c == "." and i + 1 < n and src[i + 1].isdigit()):
            m = NUMBER_RE.match(src, i)
            assert m is not None
            tokens.append(Token("number", m.group(0), line, pending))
            pending = []
            i = m.end()
            continue
        matched = None
        for op in OPS:
            if src.startswith(op, i):
                matched = op
                break
        if matched is None:
            fail(f"unexpected character {c!r}", line)
        tokens.append(Token("op", matched, line, pending))
        pending = []
        i += len(matched)
    tokens.append(Token("eof", "", line, pending))
    return tokens


# ============================================================================
# AST
# ============================================================================

@dataclass
class Type:
    name: str
    args: list = field(default_factory=list)  # list[Type] | int (array length)


@dataclass
class StructField:
    name: str
    type: Type
    comments: list
    line: int


@dataclass
class Struct:
    name: str
    fields: list
    comments: list
    line: int


@dataclass
class ConstDecl:
    name: str
    type: Type
    expr: Any
    comments: list
    line: int
    emit_name: str = ""
    itype: Any = None


@dataclass
class GlobalVar:
    name: str
    type: Type
    attrs: list
    kind: str  # 'uniform' | 'texture' | 'sampler' | 'other'
    comments: list
    line: int
    binding: Optional[int] = None


@dataclass
class Param:
    name: str
    type: Type
    line: int
    emit_name: str = ""
    itype: Any = None


@dataclass
class Func:
    name: str
    params: list
    ret: Optional[Type]
    body: "Block"
    attrs: list
    comments: list
    line: int
    emit_name: str = ""
    is_entry: bool = False
    return_internal: Any = None
    callees: set = field(default_factory=set)


@dataclass
class Block:
    stmts: list
    line: int
    end_line: int
    comments: list = field(default_factory=list)
    end_comments: list = field(default_factory=list)  # comments attached to the closing '}'


@dataclass
class Decl:
    kind: str  # 'let' | 'var'
    name: str
    type: Optional[Type]
    init: Any
    line: int
    comments: list
    emit_name: str = ""
    itype: Any = None


@dataclass
class Assign:
    target: Any
    op: str
    value: Any
    line: int
    comments: list


@dataclass
class ExprStmt:
    expr: Any
    line: int
    comments: list


@dataclass
class Return:
    expr: Any
    line: int
    comments: list


@dataclass
class If:
    cond: Any
    then: Block
    els: Any  # Block | If | None
    line: int
    comments: list


@dataclass
class For:
    init: Any
    cond: Any
    update: Any
    body: Block
    line: int
    comments: list
    end_line: int = 0


@dataclass
class While:
    cond: Any
    body: Block
    line: int
    comments: list
    end_line: int = 0


@dataclass
class Break:
    line: int
    comments: list


@dataclass
class Continue:
    line: int
    comments: list


@dataclass
class Discard:
    line: int
    comments: list


@dataclass
class IntLit:
    value: str
    unsigned: bool
    line: int
    itype: Any = None


@dataclass
class FloatLit:
    value: str
    line: int
    itype: Any = None


@dataclass
class BoolLit:
    value: bool
    line: int
    itype: Any = None


@dataclass
class Ident:
    name: str
    line: int
    resolved: str = ""
    itype: Any = None
    is_uniform: bool = False
    is_vertex_in: bool = False


@dataclass
class Member:
    base: Any
    field: str
    line: int
    itype: Any = None
    kind: str = "member"  # 'member' | 'uniform' | 'vertex_uv'
    emit_name: str = ""


@dataclass
class Index:
    base: Any
    index: Any
    line: int
    itype: Any = None


@dataclass
class Call:
    name: str
    template: Optional[Type]
    args: list
    line: int
    itype: Any = None
    kind: str = ""  # 'ctor' | 'cast' | 'user' | 'builtin' | 'texture_load' | 'texture_sample' | 'select'
    emit_name: str = ""


@dataclass
class Unary:
    op: str
    expr: Any
    line: int
    itype: Any = None


@dataclass
class Binary:
    op: str
    lhs: Any
    rhs: Any
    line: int
    itype: Any = None


@dataclass
class Ternary:
    cond: Any
    then: Any
    els: Any
    line: int
    itype: Any = None


@dataclass
class TranslationUnit:
    structs: list = field(default_factory=list)
    consts: list = field(default_factory=list)
    globals: list = field(default_factory=list)
    funcs: list = field(default_factory=list)


# ============================================================================
# Parser
# ============================================================================

CTOR_NAMES = {
    "vec2", "vec3", "vec4",
    "mat2x2", "mat2x3", "mat2x4", "mat3x2", "mat3x3", "mat3x4", "mat4x2", "mat4x3", "mat4x4",
    "array",
}
CAST_NAMES = {"f32", "i32", "u32", "bool", "f16"}
ASSIGN_OPS = {"=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>="}

BINARY_LEVELS = [
    ["||"],
    ["&&"],
    ["|"],
    ["^"],
    ["&"],
    ["==", "!="],
    ["<", ">", "<=", ">="],
    ["<<", ">>"],
    ["+", "-"],
    ["*", "/", "%"],
]


class Parser:
    def __init__(self, src: str, path: str = "<src>"):
        self.tokens = tokenize(src)
        self.pos = 0
        self.path = path

    # ---- token helpers -----------------------------------------------------
    def peek(self, k: int = 0) -> Token:
        idx = min(self.pos + k, len(self.tokens) - 1)
        return self.tokens[idx]

    def at(self, value: str) -> bool:
        t = self.peek()
        return t.kind in ("op", "ident") and t.value == value

    def eat(self, expected: Optional[str] = None) -> Token:
        t = self.tokens[self.pos]
        if expected is not None and t.value != expected:
            fail(f"expected {expected!r} but found {t.value!r}", t.line)
        if t.kind != "eof":
            self.pos += 1
        return t

    def expect(self, value: str) -> Token:
        t = self.peek()
        if t.value != value or t.kind == "eof":
            fail(f"expected {value!r} but found {t.value!r}", t.line)
        return self.eat()

    def expect_ident(self) -> Token:
        t = self.peek()
        if t.kind != "ident":
            fail(f"expected identifier but found {t.value!r}", t.line)
        return self.eat()

    # ---- attributes --------------------------------------------------------
    def parse_attrs(self) -> list:
        attrs = []
        while self.at("@"):
            self.eat()
            name = self.expect_ident().value
            argtoks: list = []
            if self.at("("):
                self.eat()
                depth = 1
                while depth > 0:
                    t = self.eat()
                    if t.kind == "eof":
                        fail(f"unterminated attribute @{name}", t.line)
                    if t.value == "(":
                        depth += 1
                    elif t.value == ")":
                        depth -= 1
                        if depth == 0:
                            break
                    argtoks.append(t.value)
            attrs.append((name, argtoks))
        return attrs

    # ---- types -------------------------------------------------------------
    def parse_type(self) -> Type:
        t = self.expect_ident()
        typ = Type(t.value)
        if self.at("<"):
            self.eat()
            while True:
                if self.peek().kind == "number":
                    tok = self.eat()
                    typ.args.append(int(tok.value, 0))
                else:
                    typ.args.append(self.parse_type())
                if self.at(","):
                    self.eat(",")
                    continue
                break
            self.expect(">")
        return typ

    # ---- top level ---------------------------------------------------------
    def parse_file(self) -> TranslationUnit:
        tu = TranslationUnit()
        while self.peek().kind != "eof":
            if self.at(";"):
                self.eat()
                continue
            t0 = self.peek()
            comments = t0.leading
            attrs = self.parse_attrs()
            t = self.peek()
            if t.kind != "ident":
                fail(f"unexpected token {t.value!r} at top level", t.line)
            kw = t.value
            if kw == "import":
                while not self.at(";"):
                    if self.peek().kind == "eof":
                        fail("unterminated import", t.line)
                    self.eat()
                self.eat()
            elif kw == "struct":
                tu.structs.append(self.parse_struct(attrs, comments))
            elif kw == "const":
                tu.consts.append(self.parse_const(attrs, comments))
            elif kw == "var":
                tu.globals.append(self.parse_global_var(attrs, comments))
            elif kw == "fn":
                tu.funcs.append(self.parse_func(attrs, comments))
            elif kw == "alias":
                while not self.at(";"):
                    self.eat()
                self.eat()
            else:
                fail(f"unsupported top-level keyword {kw!r}", t.line)
        return tu

    def parse_struct(self, attrs, comments) -> Struct:
        kw = self.expect("struct")
        name = self.expect_ident().value
        self.expect("{")
        fields = []
        while not self.at("}"):
            f0 = self.peek()
            fcomments = f0.leading
            fname = self.expect_ident().value
            self.expect(":")
            ftype = self.parse_type()
            fields.append(StructField(fname, ftype, fcomments, f0.line))
            if self.at(","):
                self.eat(",")
            elif not self.at("}"):
                fail("expected ',' or '}' in struct", self.peek().line)
        self.expect("}")
        if self.at(";"):
            self.eat()
        return Struct(name, fields, comments, kw.line)

    def parse_const(self, attrs, comments) -> ConstDecl:
        kw = self.expect("const")
        name = self.expect_ident().value
        self.expect(":")
        typ = self.parse_type()
        self.expect("=")
        expr = self.parse_expr()
        self.expect(";")
        return ConstDecl(name, typ, expr, comments, kw.line)

    def parse_global_var(self, attrs, comments) -> GlobalVar:
        kw = self.expect("var")
        template: list = []
        if self.at("<"):
            self.eat()
            while True:
                template.append(self.expect_ident().value)
                if self.at(","):
                    self.eat(",")
                    continue
                break
            self.expect(">")
        name = self.expect_ident().value
        self.expect(":")
        typ = self.parse_type()
        self.expect(";")
        if "uniform" in template or (typ.name in {s for s in ()}) or typ.name[0].isupper():
            kind = "uniform"
        elif typ.name.startswith("texture_"):
            kind = "texture"
        elif typ.name == "sampler":
            kind = "sampler"
        else:
            kind = "other"
        binding = None
        for an, av in attrs:
            if an == "binding" and av:
                try:
                    binding = int("".join(av))
                except ValueError:
                    pass
        return GlobalVar(name, typ, attrs, kind, comments, kw.line, binding)

    def parse_func(self, attrs, comments) -> Func:
        kw = self.expect("fn")
        name_tok = self.expect_ident()
        self.expect("(")
        params = []
        while not self.at(")"):
            p = self.expect_ident()
            self.expect(":")
            ptype = self.parse_type()
            params.append(Param(p.value, ptype, p.line))
            if self.at(","):
                self.eat(",")
            elif not self.at(")"):
                fail("expected ',' or ')' in parameter list", self.peek().line)
        self.expect(")")
        ret = None
        if self.at("->"):
            self.eat()
            self.parse_attrs()  # @location(0) etc.
            ret = self.parse_type()
        body = self.parse_block()
        return Func(name_tok.value, params, ret, body, attrs, comments, kw.line)

    # ---- statements --------------------------------------------------------
    def parse_block(self) -> Block:
        lb = self.expect("{")
        stmts = []
        while not self.at("}"):
            if self.peek().kind == "eof":
                fail("unterminated block", lb.line)
            s = self.parse_statement()
            if s is not None:
                stmts.append(s)
        rb = self.expect("}")
        return Block(stmts, lb.line, rb.line, end_comments=rb.leading)

    def parse_statement(self):
        t = self.peek()
        if t.value == "{" and t.kind == "op":
            return self.parse_block()
        if t.value == "let" or t.value == "var":
            return self.parse_decl(True)
        if t.value == "if":
            return self.parse_if()
        if t.value == "for":
            return self.parse_for()
        if t.value == "while":
            return self.parse_while()
        if t.value == "return":
            kw = self.eat()
            expr = None
            if not self.at(";"):
                expr = self.parse_expr()
            self.expect(";")
            return Return(expr, kw.line, kw.leading)
        if t.value in ("break", "continue", "discard"):
            kw = self.eat()
            self.expect(";")
            cls = {"break": Break, "continue": Continue, "discard": Discard}[kw.value]
            return cls(kw.line, kw.leading)
        if t.value == ";":
            self.eat()
            return None
        return self.parse_simple_stmt(True)

    def parse_if(self):
        kw = self.expect("if")
        self.expect("(")
        cond = self.parse_expr()
        self.expect(")")
        then = self.parse_body_block()
        els = None
        if self.at("else"):
            self.eat("else")
            if self.at("if"):
                els = self.parse_if()
            else:
                els = self.parse_body_block()
        return If(cond, then, els, kw.line, kw.leading)

    def parse_body_block(self) -> Block:
        if self.at("{"):
            return self.parse_block()
        s = self.parse_statement()
        if isinstance(s, Block):
            return s
        return Block([s] if s is not None else [], self.peek().line, self.peek().line)

    def parse_for(self):
        kw = self.expect("for")
        self.expect("(")
        init = None
        if not self.at(";"):
            init = self.parse_simple_stmt(False)
        self.expect(";")
        cond = None
        if not self.at(";"):
            cond = self.parse_expr()
        self.expect(";")
        update = None
        if not self.at(")"):
            update = self.parse_simple_stmt(False)
        self.expect(")")
        body = self.parse_body_block()
        return For(init, cond, update, body, kw.line, kw.leading, body.end_line)

    def parse_while(self):
        kw = self.expect("while")
        self.expect("(")
        cond = self.parse_expr()
        self.expect(")")
        body = self.parse_body_block()
        return While(cond, body, kw.line, kw.leading, body.end_line)

    def parse_decl(self, expect_semi: bool):
        kw = self.eat()  # let / var
        name = self.expect_ident()
        typ = None
        if self.at(":"):
            self.eat()
            typ = self.parse_type()
        init = None
        if self.at("="):
            self.eat()
            init = self.parse_expr()
        if expect_semi:
            self.expect(";")
        return Decl(kw.value, name.value, typ, init, kw.line, kw.leading)

    def parse_simple_stmt(self, expect_semi: bool):
        t0 = self.peek()
        if t0.value in ("let", "var"):
            return self.parse_decl(expect_semi)
        expr = self.parse_expr()
        if self.peek().kind == "op" and self.peek().value in ASSIGN_OPS:
            op = self.eat()
            value = self.parse_expr()
            if expect_semi:
                self.expect(";")
            return Assign(expr, op.value, value, t0.line, t0.leading)
        if expect_semi:
            self.expect(";")
        return ExprStmt(expr, t0.line, t0.leading)

    # ---- expressions -------------------------------------------------------
    def parse_expr(self):
        return self.parse_ternary()

    def parse_ternary(self):
        cond = self.parse_binary(0)
        if self.at("?"):
            q = self.eat()
            then = self.parse_expr()
            self.expect(":")
            els = self.parse_ternary()
            return Ternary(cond, then, els, q.line)
        return cond

    def parse_binary(self, level: int):
        if level >= len(BINARY_LEVELS):
            return self.parse_unary()
        lhs = self.parse_binary(level + 1)
        while True:
            t = self.peek()
            if t.kind == "op" and t.value in BINARY_LEVELS[level]:
                op = self.eat()
                rhs = self.parse_binary(level + 1)
                lhs = Binary(op.value, lhs, rhs, op.line)
            else:
                break
        return lhs

    def parse_unary(self):
        t = self.peek()
        if t.kind == "op" and t.value in ("-", "!", "~", "+"):
            self.eat()
            e = self.parse_unary()
            return Unary(t.value, e, t.line)
        return self.parse_postfix()

    def parse_postfix(self):
        e = self.parse_primary()
        while True:
            t = self.peek()
            if t.kind == "op" and t.value == ".":
                self.eat()
                f = self.expect_ident()
                e = Member(e, f.value, f.line)
            elif t.kind == "op" and t.value == "[":
                self.eat()
                idx = self.parse_expr()
                self.expect("]")
                e = Index(e, idx, t.line)
            else:
                break
        return e

    def parse_primary(self):
        t = self.peek()
        if t.kind == "number":
            self.eat()
            text = t.value
            suffix = ""
            if not text.lower().startswith("0x"):
                while text and text[-1] in "fFhHiIuU":
                    suffix = text[-1] + suffix
                    text = text[:-1]
            is_float = ("." in text) or ("e" in text) or ("E" in text) or suffix in ("f", "F", "h", "H")
            if is_float:
                return FloatLit(text, t.line)
            return IntLit(text, suffix in ("u", "U"), t.line)
        if t.kind == "ident":
            if t.value == "true":
                self.eat()
                return BoolLit(True, t.line)
            if t.value == "false":
                self.eat()
                return BoolLit(False, t.line)
            if t.value in CTOR_NAMES and self.peek(1).value == "<":
                save = self.pos
                try:
                    name_tok = self.eat()
                    self.eat()  # '<'
                    targs: list = []
                    while True:
                        if self.peek().kind == "number":
                            targs.append(int(self.eat().value, 0))
                        else:
                            targs.append(self.parse_type())
                        if self.at(","):
                            self.eat(",")
                            continue
                        break
                    self.expect(">")
                    if self.at("("):
                        self.eat("(")
                        args = self.parse_args()
                        return Call(name_tok.value, Type(name_tok.value, targs), args, name_tok.line)
                except WeslError:
                    pass
                self.pos = save
            self.eat()
            name = t.value
            # path-qualified call like `sprite_fn::sample_final_color(...)` (WESL module ref)
            while self.at("::"):
                self.eat()
                name = name + "::" + self.expect_ident().value
            if self.at("("):
                self.eat("(")
                args = self.parse_args()
                return Call(name, None, args, t.line)
            if "::" in name:
                fail(f"unexpected path expression {name!r}")
            return Ident(name, t.line)
        if t.kind == "op" and t.value == "(":
            self.eat()
            e = self.parse_expr()
            self.expect(")")
            return e
        fail(f"unexpected token {t.value!r} in expression", t.line)

    def parse_args(self) -> list:
        args = []
        while not self.at(")"):
            args.append(self.parse_expr())
            if self.at(","):
                self.eat(",")
            elif not self.at(")"):
                fail("expected ',' or ')' in call arguments", self.peek().line)
        self.expect(")")
        return args


# ============================================================================
# Type system
# ============================================================================

# Internal type representation (tuples):
#   ('s', 'f32'|'i32'|'u32'|'bool')     scalar
#   ('v', n, elem)                       vector
#   ('m', cols, rows)                    matrix (f32)
#   ('a', elem_type, length)             fixed-size array
#   ('tex', sample_scalar)               texture_2d<f32>
#   ('sampler',)                         sampler
#   ('struct', name)                     struct (uniform)
#   ('vertex_out',)                      VertexOutput entry param
#   ('void',)

SCALAR_GO = {"f32": "float", "i32": "int", "u32": "uint", "bool": "bool"}
VEC_GO = {"f32": "vec", "i32": "ivec", "u32": "uvec", "bool": "bvec"}
WGSL_SCALARS = {"f32", "i32", "u32", "bool"}


def wtype_to_internal(t: Type, structs: dict, line: int = 0):
    n = t.name
    if n in WGSL_SCALARS:
        return ("s", n)
    if n in ("vec2", "vec3", "vec4"):
        if not t.args or not isinstance(t.args[0], Type):
            fail(f"vector type {n} needs an element type", line)
        elem = wtype_to_internal(t.args[0], structs, line)
        if elem[0] != "s":
            fail(f"bad vector element type in {n}<...>", line)
        return ("v", int(n[3]), elem[1])
    if n.startswith("mat") and len(n) == 6 and n[4] == "x":  # matCxR
        return ("m", int(n[3]), int(n[5]))
    if n.startswith("mat") and len(n) == 4:  # matN
        k = int(n[3])
        return ("m", k, k)
    if n == "array":
        if not t.args or not isinstance(t.args[0], Type):
            fail("array type needs an element type", line)
        elem = wtype_to_internal(t.args[0], structs, line)
        length = t.args[1] if len(t.args) > 1 else None
        if not isinstance(length, int):
            fail("array length must be an integer literal", line)
        return ("a", elem, length)
    if n == "texture_2d":
        sample = wtype_to_internal(t.args[0], structs, line) if t.args and isinstance(t.args[0], Type) else ("s", "f32")
        return ("tex", sample[1] if sample[0] == "s" else "f32")
    if n == "sampler":
        return ("sampler",)
    if n == "VertexOutput":
        return ("vertex_out",)
    if n in structs:
        return ("struct", n)
    fail(f"unsupported type {n!r}", line)


def godot_type(t) -> str:
    k = t[0]
    if k == "s":
        return SCALAR_GO[t[1]]
    if k == "v":
        return f"{VEC_GO[t[2]]}{t[1]}"
    if k == "m":
        return f"mat{t[1]}" if t[1] == t[2] else f"mat{t[1]}x{t[2]}"
    if k == "a":
        return f"{godot_type(t[1])}[{t[2]}]"
    fail(f"cannot name type {t}")


def scalar_of(t) -> str:
    if t[0] == "s":
        return t[1]
    if t[0] == "v":
        return t[2]
    if t[0] == "m":
        return "f32"
    return "f32"


def fmt_num(x) -> str:
    if isinstance(x, bool):
        return "true" if x else "false"
    if isinstance(x, int):
        return str(x)
    s = repr(float(x))
    if "e" in s or "E" in s:
        return s
    if "." not in s:
        s += ".0"
    return s


def fmt_value(t, v) -> str:
    if t[0] == "v":
        return f"{godot_type(t)}({', '.join(fmt_num(x) for x in v)})"
    if t[0] == "s":
        if t[1] == "bool":
            return "true" if v else "false"
        return fmt_num(v)
    fail(f"no default formatter for type {t}")


def _uniform_decl(t, name: str) -> str:
    """`uniform <type> <name>` declaration; array fields become `uniform T name[N]`."""
    if t[0] == "a":
        return f"uniform {godot_type(t[1])} {name}[{t[2]}]"
    return f"uniform {godot_type(t)} {name}"


# ============================================================================
# Resolver (scopes, type inference, renames)
# ============================================================================

class Resolver:
    def __init__(self, tu: TranslationUnit, config: dict, config_name: str):
        self.tu = tu
        self.config = config
        self.config_name = config_name
        self.structs = {s.name: s for s in tu.structs}
        self.uv_param: str = config.get("uv_param", "uv_in")
        self.helper: str = config.get("helper", "render_pixel")

        self.uniform_var: Optional[str] = None
        self.uniform_struct_name: str = ""
        self.uniform_struct_comments: list = []
        self.uniform_fields: list = []  # [(field, itype, comments, line)]
        # additional uniform buffers (var name -> list of fields); world_water has
        # `wake_trail` and `weather`.  Primary buffer (`u`) keeps the `u_<field>` names.
        self.extra_uniform_fields: list = []  # [(buffer, field, itype, comments, line)]
        self.uniform_buffers: dict = {}  # var name -> struct name
        self.uniform_buffer_fields: dict = {}  # var name -> [(field, itype, comments, line)]
        self.texture_names: list = []
        self.texture_bindings: dict = {}
        self.samplers: set = set()
        self.consts: dict = {}  # name -> (emit_name, itype)
        self.funcs: dict = {}   # name -> Func
        self.global_names: set = set()
        self.renames: list = []  # (where, line, old, new, reason)
        self.warnings: list = []
        # Bevy VertexOutput / sprite-helper features, emitted only when the source uses them
        # (keeps the five original shaders byte-identical).
        self.uses_world_position: bool = False
        self.uses_incoming_color: bool = False
        self.world_varying: str = config.get("world_varying", "v_world_position")
        self.in_color_param: str = config.get("in_color_param", "in_color")

        self.scopes: list = []
        self.used_names: set = set()
        self.cur_func: str = ""

    # ---- helpers -----------------------------------------------------------
    def warn(self, msg: str):
        self.warnings.append(msg)

    def fresh_local(self, name: str, line: int) -> str:
        base = name
        reason = ""
        if name in RESERVED:
            base = name + "_w"
            reason = "collides with a Godot shader built-in / keyword"
        cand = base
        k = 2
        while cand in self.used_names:
            if not reason:
                reason = "would shadow another name in this function / engine global"
            cand = f"{base}_{k}"
            k += 1
        self.used_names.add(cand)
        if cand != name:
            self.renames.append((self.cur_func, line, name, cand, reason))
        return cand

    def push_scope(self):
        self.scopes.append({})

    def pop_scope(self):
        self.scopes.pop()

    def lookup_local(self, name: str):
        for sc in reversed(self.scopes):
            if name in sc:
                return sc[name]
        return None

    # ---- analysis ----------------------------------------------------------
    def analyze(self):
        self.classify_globals()
        self.name_globals()
        self.resolve_consts()
        entry_funcs = [f for f in self.tu.funcs if f.is_entry]
        if len(entry_funcs) != 1:
            fail(f"expected exactly one @fragment entry point, found {len(entry_funcs)}")
        for fn in self.tu.funcs:
            self.resolve_func(fn)

    def classify_globals(self):
        for g in self.tu.globals:
            if g.kind == "uniform":
                st = self.structs.get(g.type.name)
                if st is None:
                    fail(f"uniform type {g.type.name} is not a struct in this file", g.line)
                fields = [
                    (f.name, wtype_to_internal(f.type, self.structs, f.line), f.comments, f.line)
                    for f in st.fields
                ]
                self.uniform_buffers[g.name] = st.name
                self.uniform_buffer_fields[g.name] = fields
                if self.uniform_var is None:
                    self.uniform_var = g.name
                    self.uniform_struct_name = st.name
                    self.uniform_struct_comments = st.comments
                    self.uniform_fields = fields
                else:
                    for fname, ftype, comments, line in fields:
                        self.extra_uniform_fields.append((g.name, fname, ftype, comments, line))
            elif g.kind == "texture":
                self.texture_names.append(g.name)
                self.texture_bindings[g.name] = g.binding
            elif g.kind == "sampler":
                self.samplers.add(g.name)
            else:
                fail(f"unsupported global var {g.name}: {g.type.name}", g.line)
        if self.uniform_var is None:
            fail("no uniform buffer found")
        # validate texture config
        cfg_tex = self.config.get("textures", {})
        for t in self.texture_names:
            if t not in cfg_tex:
                fail(f"texture {t!r} has no sampler hint in the SHADERS[{self.config_name!r}]['textures'] config")
        for t in cfg_tex:
            if t not in self.texture_names:
                fail(f"SHADERS[{self.config_name!r}]['textures'] lists {t!r} but the source declares no such texture")
        # validate defaults keys (primary buffer: <field>; extra buffers: <buffer>.<field>)
        field_names = [f[0] for f in self.uniform_fields]
        extra_names = {f"{buf}.{fname}" for buf, fname, _t, _c, _l in self.extra_uniform_fields}
        for k, v in self.config.get("uniform_defaults", {}).items():
            if k not in field_names and k not in extra_names:
                fail(f"SHADERS[{self.config_name!r}]['uniform_defaults'] lists unknown field {k!r}")
            if v is None:
                # None = explicit "no initializer" (uniform arrays)
                continue

    def name_globals(self):
        self.global_names = {self.uv_param, self.helper, "fragment"}
        for fname, ftype, _c, _l in self.uniform_fields:
            self.global_names.add("u_" + fname)
        for buf, fname, _t, _c, _l in self.extra_uniform_fields:
            self.global_names.add(f"{buf}_{fname}")
        self.global_names.update(self.texture_names)
        self.global_names.add(self.world_varying)
        self.global_names.add(self.in_color_param)

        def pick(name, what, line):
            base = name + "_w" if name in RESERVED else name
            cand = base
            k = 2
            while cand in self.global_names:
                cand = f"{base}_{k}"
                k += 1
            self.global_names.add(cand)
            if cand != name:
                self.renames.append((what, line, name, cand, "collides with a Godot built-in / another global"))
            return cand

        for c in self.tu.consts:
            c.emit_name = pick(c.name, "<module>", c.line)
        for fn in self.tu.funcs:
            fn.is_entry = any(a[0] == "fragment" for a in fn.attrs)
            if fn.is_entry:
                fn.emit_name = self.helper
            else:
                fn.emit_name = pick(fn.name, "<module>", fn.line)
            # register the signature before any body is resolved (calls may come earlier in the file)
            fn.return_internal = (
                wtype_to_internal(fn.ret, self.structs, fn.line) if fn.ret is not None else ("void",)
            )
            if fn.name in self.funcs:
                fail(f"duplicate function name {fn.name!r}", fn.line)
            self.funcs[fn.name] = fn

    def resolve_consts(self):
        self.scopes = []
        for c in self.tu.consts:
            self.cur_func = "<module>"
            self.used_names = set()
            declared = wtype_to_internal(c.type, self.structs, c.line)
            it = self.resolve_expr(c.expr)
            c.itype = declared
            if it != declared:
                self.warn(f"const {c.name}: declared {declared} but initializer inferred {it}")
            self.consts[c.name] = (c.emit_name, declared)

    # ---- function / statement resolution ------------------------------------
    def resolve_func(self, fn: Func):
        self.cur_func = fn.name
        self.used_names = set(self.global_names)
        self.scopes = [dict()]
        if fn.ret is None:
            fn.return_internal = ("void",)
        else:
            fn.return_internal = wtype_to_internal(fn.ret, self.structs, fn.line)
        if fn.is_entry and fn.return_internal != ("v", 4, "f32"):
            fail("@fragment entry point must return vec4<f32>", fn.line)
        for p in fn.params:
            if p.type.name == "VertexOutput":
                p.itype = ("vertex_out",)
                p.emit_name = self.uv_param
                self.used_names.add(self.uv_param)
                self.scopes[0][p.name] = (p.itype, p.emit_name, "vertex_in")
            else:
                p.itype = wtype_to_internal(p.type, self.structs, p.line)
                p.emit_name = self.fresh_local(p.name, p.line)
                self.scopes[0][p.name] = (p.itype, p.emit_name, "local")
        self.resolve_block(fn.body, new_scope=False)
        self.scopes = []

    def resolve_block(self, block: Block, new_scope: bool = True):
        if new_scope:
            self.push_scope()
        for s in block.stmts:
            self.resolve_stmt(s)
        if new_scope:
            self.pop_scope()

    def resolve_stmt(self, s):
        if isinstance(s, Decl):
            declared = wtype_to_internal(s.type, self.structs, s.line) if s.type is not None else None
            init_t = self.resolve_expr(s.init) if s.init is not None else None
            t = declared if declared is not None else init_t
            if t is None:
                fail(f"cannot infer type of '{s.name}' (no annotation, no initializer)", s.line)
            if declared is not None and init_t is not None and declared != init_t:
                self.warn(f"line {s.line}: {s.kind} {s.name}: annotated {declared} but initializer inferred {init_t}")
            s.itype = t
            s.emit_name = self.fresh_local(s.name, s.line)
            if s.name in self.scopes[-1]:
                fail(f"redeclaration of '{s.name}' in the same scope", s.line)
            self.scopes[-1][s.name] = (t, s.emit_name, "local")
        elif isinstance(s, Assign):
            self.resolve_expr(s.target)
            self.resolve_expr(s.value)
            tt = s.target.itype
            vt = s.value.itype
            if tt is not None and vt is not None and tt != vt:
                self.warn(f"line {s.line}: assignment type mismatch {tt} vs {vt}")
        elif isinstance(s, ExprStmt):
            self.resolve_expr(s.expr)
        elif isinstance(s, Return):
            if s.expr is not None:
                self.resolve_expr(s.expr)
        elif isinstance(s, If):
            self.resolve_expr(s.cond)
            self.resolve_block(s.then)
            if s.els is not None:
                if isinstance(s.els, Block):
                    self.resolve_block(s.els)
                else:
                    self.resolve_stmt(s.els)
        elif isinstance(s, For):
            self.push_scope()
            if s.init is not None:
                self.resolve_stmt(s.init)
            if s.cond is not None:
                self.resolve_expr(s.cond)
            if s.update is not None:
                self.resolve_stmt(s.update)
            self.resolve_block(s.body)
            self.pop_scope()
        elif isinstance(s, While):
            self.resolve_expr(s.cond)
            self.resolve_block(s.body)
        elif isinstance(s, (Break, Continue, Discard)):
            pass
        elif isinstance(s, Block):
            self.resolve_block(s)
        else:
            fail(f"internal: unhandled statement {type(s).__name__}", getattr(s, "line", None))

    def resolve_expr(self, e):
        if isinstance(e, IntLit):
            e.itype = ("s", "u32" if e.unsigned else "i32")
            return e.itype
        if isinstance(e, FloatLit):
            e.itype = ("s", "f32")
            return e.itype
        if isinstance(e, BoolLit):
            e.itype = ("s", "bool")
            return e.itype
        if isinstance(e, Ident):
            return self.resolve_ident(e)
        if isinstance(e, Member):
            return self.resolve_member(e)
        if isinstance(e, Index):
            bt = self.resolve_expr(e.base)
            self.resolve_expr(e.index)
            if bt[0] == "v":
                e.itype = ("s", bt[2])
            elif bt[0] == "a":
                e.itype = bt[1]
            elif bt[0] == "m":
                e.itype = ("v", bt[2], "f32")
            else:
                fail(f"cannot index type {bt}", e.line)
            return e.itype
        if isinstance(e, Call):
            return self.resolve_call(e)
        if isinstance(e, Unary):
            t = self.resolve_expr(e.expr)
            if e.op == "!":
                if t[0] == "v":
                    e.itype = ("v", t[1], "bool")
                elif t == ("s", "bool"):
                    e.itype = t
                else:
                    fail(f"'!' applied to {t}", e.line)
            elif e.op == "+":
                e.itype = t
            else:
                e.itype = t
            return e.itype
        if isinstance(e, Binary):
            a = self.resolve_expr(e.lhs)
            b = self.resolve_expr(e.rhs)
            e.itype = binary_result_type(e.op, a, b, e.line)
            return e.itype
        if isinstance(e, Ternary):
            self.resolve_expr(e.cond)
            a = self.resolve_expr(e.then)
            b = self.resolve_expr(e.els)
            if a != b:
                self.warn(f"line {e.line}: ternary branches differ ({a} vs {b})")
            e.itype = a
            return e.itype
        fail(f"internal: unhandled expression {type(e).__name__}")

    def resolve_ident(self, e: Ident):
        ent = self.lookup_local(e.name)
        if ent is not None:
            t, emit, tag = ent
            e.itype = t
            if tag == "vertex_in":
                e.is_vertex_in = True
                e.resolved = ""
            else:
                e.resolved = emit
            return t
        if e.name in self.uniform_buffers:
            e.itype = ("struct", self.uniform_buffers[e.name])
            e.is_uniform = True
            return e.itype
        if e.name in self.consts:
            emit, t = self.consts[e.name]
            e.resolved = emit
            e.itype = t
            return t
        if e.name in self.texture_names:
            e.itype = ("tex", "f32")
            e.resolved = e.name
            return e.itype
        fail(f"unknown identifier {e.name!r}", e.line)

    def resolve_member(self, e: Member):
        base = e.base
        if (isinstance(base, Ident) and base.name in self.uniform_buffers
                and self.lookup_local(base.name) is None):
            self.resolve_ident(base)
            buf = base.name
            prefix = ("u_" if buf == self.uniform_var else buf + "_")
            for fname, ftype, _c, _l in self.uniform_buffer_fields[buf]:
                if fname == e.field:
                    e.kind = "uniform"
                    e.emit_name = prefix + fname
                    e.itype = ftype
                    return ftype
            fail(f"uniform struct {self.uniform_buffers[buf]} has no field {e.field!r}", e.line)
        bt = self.resolve_expr(base)
        if bt[0] == "vertex_out":
            if e.field == "uv":
                e.kind = "vertex_uv"
                e.emit_name = self.uv_param
                e.itype = ("v", 2, "f32")
                return e.itype
            if e.field == "world_position":
                # Bevy VertexOutput.world_position (world px, Y up) -> varying filled in
                # vertex() from MODEL_MATRIX (see emit_file/translate).
                self.uses_world_position = True
                e.kind = "vertex_world"
                e.emit_name = self.world_varying
                e.itype = ("v", 4, "f32")
                return e.itype
            fail(
                f"unsupported VertexOutput field .{e.field} (only .uv and .world_position are translated)",
                e.line,
            )
        if bt[0] == "struct":
            st = self.structs.get(bt[1])
            if st is not None:
                for f in st.fields:
                    if f.name == e.field:
                        e.itype = wtype_to_internal(f.type, self.structs, f.line)
                        return e.itype
            fail(f"struct {bt[1]} has no field {e.field!r}", e.line)
        if bt[0] == "v":
            n, elem = bt[1], bt[2]
            f = e.field
            if not (1 <= len(f) <= 4) or any(ch not in "xyzwrgba" for ch in f):
                fail(f"bad swizzle .{f}", e.line)
            e.itype = ("s", elem) if len(f) == 1 else ("v", len(f), elem)
            return e.itype
        fail(f"cannot access .{e.field} on type {bt}", e.line)

    def resolve_call(self, e: Call):
        # Bevy sprite-mesh helper: the sprite texture + tint + alpha-discard result is the
        # fragment's incoming COLOR in Godot (node TEXTURE sampled at UV * modulate).
        if "::" in e.name:
            if e.name.endswith("::sample_final_color"):
                if len(e.args) != 2:
                    fail(f"{e.name}() expects 2 arguments, got {len(e.args)}", e.line)
                # arg 0 = uv (resolved for type checking); arg 1 = instance_index (no Godot
                # equivalent: each material/quad is one draw, instance data is baked into uniforms)
                self.resolve_expr(e.args[0])
                a1 = e.args[1]
                if not (isinstance(a1, Member) and a1.field == "instance_index"):
                    fail(f"{e.name}() second argument must be VertexOutput.instance_index", e.line)
                self.uses_incoming_color = True
                e.kind = "incoming_color"
                e.itype = ("v", 4, "f32")
                return e.itype
            fail(f"unsupported imported helper call {e.name}()", e.line)
        # texture builtins need the raw args checked before generic resolution
        if e.name in ("textureLoad", "textureSampleLevel", "textureSample"):
            if len(e.args) < 2 or not isinstance(e.args[0], Ident):
                fail(f"{e.name}() expects a texture binding as its first argument", e.line)
            tex = e.args[0].name
            if self.lookup_local(tex) is not None or tex not in self.texture_names:
                fail(f"{e.name}() first argument {tex!r} is not a declared texture binding", e.line)
            if e.name in ("textureSampleLevel", "textureSample"):
                if not isinstance(e.args[1], Ident):
                    fail(f"{e.name}() expects a sampler binding as its second argument", e.line)
                samp = e.args[1].name
                expected = tex[:-4] + "_sampler" if tex.endswith("_tex") else tex + "_sampler"
                if samp != expected:
                    fail(f"{e.name}() pairs texture {tex!r} with sampler {samp!r}; expected {expected!r}", e.line)
            tys = []
            for i, a in enumerate(e.args):
                if e.name in ("textureSampleLevel", "textureSample") and i == 1:
                    # the sampler operand is folded into the sampler2D uniform; it is never emitted
                    a.itype = ("sampler",)
                    tys.append(a.itype)
                else:
                    tys.append(self.resolve_expr(a))
            if e.name == "textureLoad":
                if len(tys) not in (2, 3):
                    fail(f"textureLoad() expects 2 or 3 arguments, got {len(tys)}", e.line)
                e.kind = "texture_load"
            else:
                want = 4 if e.name == "textureSampleLevel" else 3
                if len(tys) != want:
                    fail(f"{e.name}() expects {want} arguments, got {len(tys)}", e.line)
                e.kind = "texture_sample"
            e.itype = ("v", 4, "f32")
            return e.itype

        argtypes = [self.resolve_expr(a) for a in e.args]
        name = e.name
        if e.template is not None:
            ct = wtype_to_internal(e.template, self.structs, e.line)
            if ct[0] == "a" and len(e.args) != ct[2]:
                fail(f"array constructor needs {ct[2]} arguments, got {len(e.args)}", e.line)
            e.kind = "ctor"
            e.itype = ct
            return ct
        if name in CAST_NAMES:
            if len(e.args) != 1:
                fail(f"cast {name}() takes exactly 1 argument", e.line)
            e.kind = "cast"
            e.emit_name = {"f32": "float", "i32": "int", "u32": "uint", "bool": "bool", "f16": "float"}[name]
            e.itype = ("s", "f32" if name == "f16" else name)
            return e.itype
        if name in self.funcs:
            fn = self.funcs[name]
            nparams = len(fn.params)
            if len(e.args) != nparams:
                fail(f"{name}() expects {nparams} arguments, got {len(e.args)}", e.line)
            e.kind = "user"
            e.emit_name = fn.emit_name
            e.itype = fn.return_internal
            if self.cur_func in self.funcs:
                self.funcs[self.cur_func].callees.add(name)
            return e.itype
        if name == "select":
            if len(argtypes) != 3:
                fail("select() expects 3 arguments", e.line)
            e.kind = "select"
            e.itype = argtypes[0]
            if argtypes[1] != argtypes[0]:
                self.warn(f"line {e.line}: select() argument types differ {argtypes[0]} vs {argtypes[1]}")
            return e.itype
        e.itype = builtin_return_type(name, argtypes, e.line)
        e.kind = "builtin"
        e.emit_name = BUILTIN_MAP.get(name, name)
        return e.itype


def binary_result_type(op: str, a, b, line: int):
    if op in ("&&", "||"):
        if a != ("s", "bool") or b != ("s", "bool"):
            fail(f"'{op}' expects bool operands, got {a} and {b}", line)
        return ("s", "bool")
    if op in ("==", "!=", "<", ">", "<=", ">="):
        if a[0] == "v":
            return ("v", a[1], "bool")
        if b[0] == "v":
            return ("v", b[1], "bool")
        return ("s", "bool")
    if op in ("<<", ">>", "&", "|", "^"):
        return a
    # arithmetic
    if a[0] == "m" and b[0] == "v":
        return ("v", a[2], "f32")
    if a[0] == "v" and b[0] == "m":
        return ("v", b[1], "f32")
    if a[0] == "m" and b[0] == "m":
        return a
    if a[0] == "m" or b[0] == "m":
        return a if a[0] == "m" else b
    if a[0] == "v" and b[0] == "v":
        if a[1] != b[1]:
            fail(f"vector sizes differ in '{op}': {a} vs {b}", line)
        return a
    if a[0] == "v":
        return a
    if b[0] == "v":
        return b
    return a


def builtin_return_type(name: str, args: list, line: int):
    if not args:
        fail(f"{name}() called with no arguments", line)
    if name in ("length", "distance", "dot", "determinant"):
        return ("s", "f32")
    if name in ("all", "any"):
        return ("s", "bool")
    if name == "cross":
        return ("v", 3, "f32")
    if name == "smoothstep":
        return args[2]
    if name == "step":
        return args[1]
    if name in BINARY_SAME_ARG0 or name == "select":
        return args[0]
    if name in UNARY_MATH:
        return args[0]
    if name == "transpose":
        m = args[0]
        if m[0] != "m":
            fail("transpose() expects a matrix", line)
        return ("m", m[2], m[1])
    fail(f"unsupported builtin function {name}()", line)


# ============================================================================
# Code emitter
# ============================================================================

def order_functions(funcs: list) -> list:
    """Godot's shader compiler resolves calls only against functions defined earlier in
    the file ("No matching function found" for forward calls, verified on 4.8).  Emit
    functions in a stable topological order: callees before callers, source order otherwise,
    and the @fragment entry helper last (after everything it calls)."""
    by_name = {f.name: f for f in funcs}
    order: list = []
    state: dict = {}

    def visit(fn, stack):
        st = state.get(fn.name, 0)
        if st == 2:
            return
        if st == 1:
            # recursion (not used by these shaders) would need a forward declaration anyway
            fail(f"recursive function call cycle through {fn.name!r} is not supported", fn.line)
        state[fn.name] = 1
        for dep in fn.callees:
            if dep in by_name and dep != fn.name:
                visit(by_name[dep], stack + [fn.name])
        state[fn.name] = 2
        order.append(fn)

    for fn in funcs:
        if not fn.is_entry:
            visit(fn, [])
    for fn in funcs:
        if fn.is_entry:
            order.append(fn)
    return order


class Emitter:
    def __init__(self, resolver: Resolver):
        self.r = resolver
        self.lines: list = []
        self.last_src_line = -1

    def pad(self, ind: int) -> str:
        return "    " * ind

    def blank_before(self, src_line: int):
        if self.last_src_line >= 0 and src_line > self.last_src_line + 1:
            if self.lines and self.lines[-1] != "":
                self.lines.append("")

    def emit_comments(self, comments: list, ind: int):
        for text, _ln in comments:
            self.lines.append(self.pad(ind) + "//" + text)

    # ---- statements --------------------------------------------------------
    def stmt_end_line(self, s) -> int:
        if isinstance(s, If):
            e = s
            while isinstance(e, If):
                if e.els is None:
                    last = e.then
                    break
                if isinstance(e.els, If):
                    e = e.els
                    continue
                last = e.els
                break
            return last.end_line
        if isinstance(s, (For, While)):
            return s.end_line or s.body.end_line
        if isinstance(s, Block):
            return s.end_line
        return s.line

    def emit_stmt(self, s, ind: int):
        if s is None:
            return
        first_line = s.comments[0][1] if s.comments else s.line
        self.blank_before(first_line)
        self.emit_comments(s.comments, ind)
        pad = self.pad(ind)
        if isinstance(s, Decl):
            t = s.itype
            if t[0] == "a":
                base = godot_type(t[1])
                if s.init is not None:
                    self.lines.append(f"{pad}{base} {s.emit_name}[{t[2]}] = {self.expr(s.init)};")
                else:
                    self.lines.append(f"{pad}{base} {s.emit_name}[{t[2]}];")
            else:
                if s.init is not None:
                    self.lines.append(f"{pad}{godot_type(t)} {s.emit_name} = {self.expr(s.init)};")
                else:
                    self.lines.append(f"{pad}{godot_type(t)} {s.emit_name};")
        elif isinstance(s, Assign):
            self.lines.append(f"{pad}{self.expr(s.target)} {s.op} {self.expr(s.value)};")
        elif isinstance(s, ExprStmt):
            self.lines.append(f"{pad}{self.expr(s.expr)};")
        elif isinstance(s, Return):
            if s.expr is None:
                self.lines.append(f"{pad}return;")
            else:
                self.lines.append(f"{pad}return {self.expr(s.expr)};")
        elif isinstance(s, Break):
            self.lines.append(f"{pad}break;")
        elif isinstance(s, Continue):
            self.lines.append(f"{pad}continue;")
        elif isinstance(s, Discard):
            self.lines.append(f"{pad}discard;")
        elif isinstance(s, If):
            self.emit_if(s, ind)
        elif isinstance(s, For):
            init = self.simple_str(s.init)
            cond = self.expr(s.cond) if s.cond is not None else ""
            upd = self.simple_str(s.update)
            self.lines.append(f"{pad}for ({init}; {cond}; {upd}) {{")
            self.last_src_line = max(self.last_src_line, s.line)
            self.emit_block_body(s.body, ind + 1)
            self.lines.append(f"{pad}}}")
        elif isinstance(s, While):
            self.lines.append(f"{pad}while ({self.expr(s.cond)}) {{")
            self.last_src_line = max(self.last_src_line, s.line)
            self.emit_block_body(s.body, ind + 1)
            self.lines.append(f"{pad}}}")
        elif isinstance(s, Block):
            self.emit_block_body(s, ind)
        else:
            fail(f"internal: unhandled statement {type(s).__name__}", getattr(s, "line", None))
        self.last_src_line = max(self.stmt_end_line(s), first_line)

    def emit_if(self, s: If, ind: int):
        pad = self.pad(ind)
        self.lines.append(f"{pad}if ({self.expr(s.cond)}) {{")
        self.last_src_line = max(self.last_src_line, s.line)
        self.emit_block_body(s.then, ind + 1)
        self.emit_else(s.els, ind)

    def emit_else(self, els, ind: int):
        pad = self.pad(ind)
        if els is None:
            self.lines.append(f"{pad}}}")
        elif isinstance(els, If):
            self.lines.append(f"{pad}}} else if ({self.expr(els.cond)}) {{")
            self.last_src_line = max(self.last_src_line, els.line)
            self.emit_block_body(els.then, ind + 1)
            self.emit_else(els.els, ind)
        else:
            self.lines.append(f"{pad}}} else {{")
            self.last_src_line = max(self.last_src_line, els.line)
            self.emit_block_body(els, ind + 1)
            self.lines.append(f"{pad}}}")

    def emit_block_body(self, block: Block, ind: int):
        for st in block.stmts:
            self.emit_stmt(st, ind)
        if block.end_comments:
            # comments that sat on the closing '}' in the source (typically trailing
            # same-line comments of the last statement, or an empty block's only content)
            first = block.end_comments[0][1]
            self.blank_before(first)
            self.emit_comments(block.end_comments, ind)
            self.last_src_line = max(self.last_src_line, block.end_comments[-1][1])
        self.last_src_line = max(self.last_src_line, block.end_line)

    def simple_str(self, s) -> str:
        if s is None:
            return ""
        if isinstance(s, Decl):
            t = s.itype
            ty = godot_type(t)
            if s.init is not None:
                return f"{ty} {s.emit_name} = {self.expr(s.init)}"
            return f"{ty} {s.emit_name}"
        if isinstance(s, Assign):
            return f"{self.expr(s.target)} {s.op} {self.expr(s.value)}"
        if isinstance(s, ExprStmt):
            return self.expr(s.expr)
        fail(f"unsupported simple statement {type(s).__name__}")

    # ---- expressions -------------------------------------------------------
    def expr(self, e) -> str:
        if isinstance(e, IntLit):
            # keep the WGSL unsigned suffix: `3u` must stay uint in Godot (min(uint, 3)
            # otherwise mixes uint and int and fails to compile)
            return e.value + ("u" if e.unsigned else "")
        if isinstance(e, FloatLit):
            return e.value
        if isinstance(e, BoolLit):
            return "true" if e.value else "false"
        if isinstance(e, Ident):
            if e.is_uniform or e.is_vertex_in:
                fail(f"cannot use '{e.name}' as a value here", e.line)
            return e.resolved if e.resolved else e.name
        if isinstance(e, Member):
            if e.kind == "uniform":
                return e.emit_name
            if e.kind == "vertex_uv":
                return e.emit_name
            if e.kind == "vertex_world":
                return e.emit_name
            return f"{self.expr(e.base)}.{e.field}"
        if isinstance(e, Index):
            return f"{self.expr(e.base)}[{self.expr(e.index)}]"
        if isinstance(e, Unary):
            return f"({e.op}{self.expr(e.expr)})"
        if isinstance(e, Binary):
            # WGSL compares vectors component-wise into a bvecN; GLSL/Godot rejects
            # operators on vectors and requires lessThan()/equal()/... instead.
            if e.op in ("<", ">", "<=", ">=", "==", "!=") and (
                (e.lhs.itype is not None and e.lhs.itype[0] == "v")
                or (e.rhs.itype is not None and e.rhs.itype[0] == "v")
            ):
                fn = {
                    "<": "lessThan", ">": "greaterThan",
                    "<=": "lessThanEqual", ">=": "greaterThanEqual",
                    "==": "equal", "!=": "notEqual",
                }[e.op]
                return f"{fn}({self.expr(e.lhs)}, {self.expr(e.rhs)})"
            return f"({self.expr(e.lhs)} {e.op} {self.expr(e.rhs)})"
        if isinstance(e, Ternary):
            return f"(({self.expr(e.cond)}) ? ({self.expr(e.then)}) : ({self.expr(e.els)}))"
        if isinstance(e, Call):
            return self.call(e)
        fail(f"internal: unhandled expression {type(e).__name__}")

    def call(self, c: Call) -> str:
        args = [self.expr(a) for a in c.args]
        if c.kind == "ctor":
            if c.itype[0] == "m":
                cols, rows = c.itype[1], c.itype[2]
                # Godot has no matN(scalar, scalar, ...) constructor (GLSL does): build the
                # column vectors explicitly (column-major, same order as WGSL).
                if args and all(a.itype[0] == "s" for a in c.args) and len(args) == cols * rows:
                    columns = []
                    for ci in range(cols):
                        comps = args[ci * rows:(ci + 1) * rows]
                        columns.append(f"vec{rows}({', '.join(comps)})")
                    return f"{godot_type(c.itype)}({', '.join(columns)})"
            return f"{godot_type(c.itype)}({', '.join(args)})"
        if c.kind == "cast":
            return f"{c.emit_name}({', '.join(args)})"
        if c.kind == "incoming_color":
            return self.r.in_color_param
        if c.kind == "user":
            return f"{c.emit_name}({', '.join(args)})"
        if c.kind == "texture_load":
            if len(args) == 2:
                return f"texelFetch({args[0]}, {args[1]}, 0)"
            return f"texelFetch({args[0]}, {args[1]}, {args[2]})"
        if c.kind == "texture_sample":
            # textureSampleLevel(tex, sampler, uv, level) / textureSample(tex, sampler, uv)
            return f"texture({args[0]}, {args[2]})"
        if c.kind == "select":
            cond_t = c.args[2].itype
            if cond_t is not None and cond_t[0] == "v":
                # component-wise select: mix(a, b, bvecN) is valid in Godot 4.8
                return f"mix({args[0]}, {args[1]}, {args[2]})"
            # scalar-bool select: mix(vec3, vec3, bool) is NOT valid in Godot 4.8;
            # ternary `cond ? b : a` is (verified headless).
            return f"(({args[2]}) ? ({args[1]}) : ({args[0]}))"
        if c.kind == "builtin":
            return f"{c.emit_name}({', '.join(args)})"
        fail(f"internal: unhandled call {c.name}()", c.line)

    # ---- file --------------------------------------------------------------
    def emit_file(self) -> str:
        r = self.r
        cfg = r.config
        out: list = []

        out.append("// " + "=" * 76)
        out.append(f"// {cfg['output_name']} -- GENERATED FILE, do not edit by hand.")
        out.append(f"// Source: {cfg['source']} (WESL/WGSL, Bevy)")
        out.append(f"// Regenerate: python3 godot/tools/wesl_to_gdshader.py --shader {r.config_name}")
        doc_path = cfg.get("doc") or (
            "godot/docs/research/09c-world-shaders.md"
            if cfg.get("source", "").startswith("src/smooth_terrain/")
            else "godot/docs/research/02b-shader-port-notes.md"
        )
        out.append(f"// Uniform map / notes: {doc_path}")
        out.append("// " + "=" * 76)
        out.append("")
        out.append("shader_type canvas_item;")
        out.append(f"render_mode {cfg.get('render_mode', 'unshaded')};")
        if r.uses_world_position:
            out.append("")
            out.append("// VertexOutput.world_position (Bevy mesh2d world px, Y up).")
            out.append("// Filled in vertex(): canvas/world px from MODEL_MATRIX, Y flipped (Godot Y-down).")
            out.append(f"varying vec4 {r.world_varying};")

        # ---- uniforms
        out.append("")
        out.append(f"// ---- Uniforms: struct {r.uniform_struct_name} flattened, one uniform per field,")
        out.append("//      in the exact declaration order of the Rust struct. GDScript:")
        out.append("//      material.set_shader_parameter(\"u_<field>\", Vector4(x, y, z, w)) ----")
        if r.uniform_struct_comments:
            out.append("")
            for text, _ln in r.uniform_struct_comments:
                out.append("//" + text)
        defaults = cfg.get("uniform_defaults", {})
        for fname, ftype, comments, _line in r.uniform_fields:
            out.append("")
            for text, _ln in comments:
                out.append("//" + text)
            decl = _uniform_decl(ftype, "u_" + fname)
            if fname in defaults and defaults[fname] is not None:
                if ftype[0] == "a":
                    fail(f"SHADERS[{r.config_name!r}]['uniform_defaults']: array field {fname!r} cannot have a default")
                decl += f" = {fmt_value(ftype, defaults[fname])}"
            out.append(decl + ";")

        # extra uniform buffers (binding 13/14 in world_water): <buffer>_<field>
        if r.extra_uniform_fields:
            out.append("")
            out.append("// ---- Additional uniform buffers (WGSL var<uniform> <buffer>: <Struct>),")
            out.append("//      flattened as <buffer>_<field> in struct order ----")
            for buf, fname, ftype, comments, _line in r.extra_uniform_fields:
                out.append("")
                for text, _ln in comments:
                    out.append("//" + text)
                decl = _uniform_decl(ftype, f"{buf}_{fname}")
                key = f"{buf}.{fname}"
                if key in defaults and defaults[key] is not None:
                    if ftype[0] == "a":
                        fail(f"SHADERS[{r.config_name!r}]['uniform_defaults']: array field {key!r} cannot have a default")
                    decl += f" = {fmt_value(ftype, defaults[key])}"
                out.append(decl + ";")

        if r.texture_names:
            out.append("")
            out.append("// ---- Texture bindings (WGSL texture + sampler pairs -> sampler2D with hints) ----")
            notes = cfg.get("texture_notes", {})
            for tname in r.texture_names:
                out.append("")
                b = r.texture_bindings.get(tname)
                note = notes.get(tname, "")
                line = f"// binding {b}: {tname}"
                if note:
                    line += f" -- {note}"
                out.append(line)
                out.append(f"uniform sampler2D {tname} : {cfg['textures'][tname]};")

        # Camera view -> world conversion for the vertex world_position varying. The port
        # draws world-space overlays/sprites under camera-transformed roots, so
        # MODEL_MATRIX * VERTEX is in 480x270 view pixels; the shader's world_position needs
        # world screen px (Bevy convention). Layers set this to (snapped.x, snapped.y, zoom, 0).
        if r.uses_world_position:
            out.append("")
            out.append("// Camera view -> world conversion for world_position: (snapped.x, snapped.y, zoom, 0).")
            out.append("uniform vec4 u_view_cam = vec4(0.0, 0.0, 1.0, 0.0);")

        # ---- constants
        if r.tu.consts:
            out.append("")
            out.append("// ---- Constants ----")
            for c in r.tu.consts:
                first = c.comments[0][1] if c.comments else c.line
                if first > self.last_src_line + 1 and self.last_src_line >= 0:
                    out.append("")
                for text, _ln in c.comments:
                    out.append("//" + text)
                out.append(f"const {godot_type(c.itype)} {c.emit_name} = {self.expr(c.expr)};")
                self.last_src_line = c.line

        # ---- functions (Godot 4.8 has no forward calls: callees must be defined first, so
        #      emit them in a stable topological order; the entry helper is emitted last)
        self.lines = []
        self.last_src_line = -1
        for fn in order_functions(r.tu.funcs):
            self.emit_function(fn)

        out.append("")
        out.extend(self.lines)

        # make sure the generated body never contains tabs / trailing whitespace
        text = "\n".join(out).rstrip() + "\n"
        return text

    def emit_function(self, fn: Func):
        first = fn.comments[0][1] if fn.comments else fn.line
        self.blank_before(first)
        self.emit_comments(fn.comments, 0)
        if fn.is_entry:
            params = f"vec2 {self.r.uv_param}"
            if self.r.uses_incoming_color:
                params += f", vec4 {self.r.in_color_param}"
            self.lines.append(f"vec4 {self.r.helper}({params}) {{")
            self.last_src_line = max(self.last_src_line, fn.line)
            self.emit_block_body(fn.body, 1)
            self.lines.append("}")
            self.last_src_line = fn.body.end_line
            return
        ret = godot_type(fn.return_internal) if fn.return_internal != ("void",) else "void"
        params = ", ".join(f"{godot_type(p.itype)} {p.emit_name}" for p in fn.params)
        self.lines.append(f"{ret} {fn.emit_name}({params}) {{")
        self.last_src_line = max(self.last_src_line, fn.line)
        self.emit_block_body(fn.body, 1)
        self.lines.append("}")
        self.last_src_line = fn.body.end_line


# ============================================================================
# Driver
# ============================================================================

def translate(src_text: str, config: dict, config_name: str):
    parser = Parser(src_text)
    tu = parser.parse_file()
    resolver = Resolver(tu, config, config_name)
    resolver.analyze()
    emitter = Emitter(resolver)
    text = emitter.emit_file()
    # entry wrapper appended after the helper; vertex() only when world_position is used
    text = text.rstrip() + "\n"
    if resolver.uses_world_position:
        text += (
            "\nvoid vertex() {\n"
            "    vec2 view_pos = (MODEL_MATRIX * vec4(VERTEX, 0.0, 1.0)).xy;\n"
            "    vec2 world_pos = u_view_cam.xy + (view_pos - vec2(240.0, 135.0)) / max(u_view_cam.z, 0.0001);\n"
            f"    {resolver.world_varying} = vec4(world_pos * vec2(1.0, -1.0), 0.0, 1.0);\n"
            "}\n"
        )
    call_args = "UV, COLOR" if resolver.uses_incoming_color else "UV"
    text += "\nvoid fragment() {\n    COLOR = " + resolver.helper + f"({call_args});\n}}\n"
    return text, resolver


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("src", nargs="?", help="input .wesl file")
    ap.add_argument("dst", nargs="?", help="output .gdshader file")
    ap.add_argument("--shader", choices=sorted(SHADERS), help="shader preset name (see SHADERS)")
    ap.add_argument("--all", action="store_true", help="regenerate all 18 shaders inside godot/shaders/")
    ap.add_argument("--check", action="store_true", help="verify generated output is unchanged (no write); implies --all unless --shader is given")
    ap.add_argument("--quiet", action="store_true", help="suppress rename / warning report")
    args = ap.parse_args(argv)

    repo_root = Path(__file__).resolve().parents[2]
    jobs = []
    if args.all or (args.check and not args.shader):
        for name in ALL_SHADERS:
            cfg = SHADERS[name]
            jobs.append((name, repo_root / cfg["source"], repo_root / cfg["output"]))
    elif args.shader:
        cfg = SHADERS[args.shader]
        src = Path(args.src) if args.src else repo_root / cfg["source"]
        dst = Path(args.dst) if args.dst else repo_root / cfg["output"]
        jobs.append((args.shader, src, dst))
    else:
        ap.error("give <src> <dst> --shader <name>, or --all, or --shader <name>")

    rc = 0
    for name, src_path, dst_path in jobs:
        if not src_path.exists():
            print(f"error: source {src_path} not found", file=sys.stderr)
            return 2
        src_text = src_path.read_text(encoding="utf-8")
        text, resolver = translate(src_text, SHADERS[name], name)
        if args.check:
            old = dst_path.read_text(encoding="utf-8") if dst_path.exists() else None
            if old != text:
                print(f"DIFF  {dst_path} is out of date (rerun without --check)", file=sys.stderr)
                rc = 1
            else:
                print(f"ok    {dst_path} up to date")
        else:
            dst_path.parent.mkdir(parents=True, exist_ok=True)
            dst_path.write_text(text, encoding="utf-8")
            print(f"wrote {dst_path} ({len(text.splitlines())} lines)")
        if not args.quiet:
            for where, line, old, new, reason in resolver.renames:
                print(f"  rename {where}:{line}  {old} -> {new}  ({reason})")
            for w in resolver.warnings:
                print(f"  warning: {w}")
            print(
                f"  {name}: {len(resolver.uniform_fields)} uniforms, "
                f"{len(resolver.texture_names)} textures, {len(resolver.tu.funcs)} functions, "
                f"{len(resolver.renames)} renames, {len(resolver.warnings)} warnings"
            )
    return rc


if __name__ == "__main__":
    sys.exit(main())
