shader_type canvas_item;
render_mode unshaded;

// Open-world water PDE — GPU port of the Beach-mode wave/foam step of `WaterSim`
// (godot/rust_core/src/water/mod.rs `step_physics_substep` with scene_kind = Beach,
// `solid_refl = 1`, boundary reflectivity 0.94, y_ratio 0.64), `damp_non_sea_cells`
// (per-cell river/pond/swamp damping from the view meta/flow textures) and
// `pack_sim_rgba` (the RGBA8 half-res sim texture the world_water shader samples).
//
// mode 0: STEP   state_tex (RGBAH: R=curr, G=prev, B=foam) -> next state (same layout)
// mode 1: PACK   state_tex -> float RGBA (0.5 + h/3, 0.5 + 0.45 dh/dx, 0.5 + 0.45 dh/dy, foam)
// mode 2: SPLAT  state_tex -> state with only a radial disturbance added (curr/prev/foam)
//
// Both state SubViewports render every active frame in tree order (A reads B's previous
// texture, then B reads A's fresh texture = one 60 Hz tick of two substeps); the pack
// SubViewport renders last reading the newest state.

uniform int u_mode = 0;
uniform sampler2D state_tex : filter_nearest, repeat_disable;
// view-sized world-water meta/flow textures (meta: R solid, G depth, B estuary;
// flow: A style/5). Bound to the layer's current ImageTextures.
uniform sampler2D meta_tex : filter_nearest, repeat_disable;
uniform sampler2D flow_tex : filter_nearest, repeat_disable;
uniform vec2 u_sim_size = vec2(240.0, 135.0);
uniform vec2 u_view_size = vec2(480.0, 270.0);
// (cx, cy, radius, strength) in sim cells; strength != 0 applies the disturbance once.
uniform vec4 u_inject = vec4(0.0, 0.0, 0.0, 0.0);
// 1 when the first substep of the tick has not consumed u_inject yet.
uniform float u_inject_armed = 0.0;

const float WAVE_SPEED = 0.44;
const float SHALLOW_SPEED_FACTOR = 0.46;
const float DAMPING = 0.9982;
const float BOUNDARY_REFLECT = 0.94;
const float Y_RATIO_SQ = 0.4096;
const float Y_SCALE = 0.64;
const float MAX_ABS_WAVE = 6.0;

vec4 view_meta(ivec2 cell) {
	return texelFetch(meta_tex, cell * 2, 0);
}

bool cell_solid(ivec2 cell) {
	return view_meta(cell).r > 0.5;
}

// Water-only 3x3 box-blurred depth (two passes), mirroring sync_sim_fields' 2-pass blur.
float cell_depth(ivec2 cell) {
	float d = 0.0;
	for (int pass = 0; pass < 2; pass++) {
		if (cell_solid(cell)) {
			d = 0.0;
			continue;
		}
		float sum = d;
		float cnt = 1.0;
		for (int oy = -1; oy <= 1; oy++) {
			for (int ox = -1; ox <= 1; ox++) {
				if (ox == 0 && oy == 0) {
					continue;
				}
				ivec2 nb = cell + ivec2(ox, oy);
				if (nb.x < 0 || nb.y < 0 || nb.x >= int(u_sim_size.x) || nb.y >= int(u_sim_size.y)) {
					continue;
				}
				if (!cell_solid(nb)) {
					sum += texelFetch(meta_tex, nb * 2, 0).g;
					cnt += 1.0;
				}
			}
		}
		d = sum / cnt;
	}
	return d;
}

// Neighbour wave height with the CPU sampling rule: out of bounds -> c * 0.94,
// solid -> c * 1.0 (new_blank solid_refl), else the neighbour's curr.
float neighbor_h(ivec2 q, float c_self) {
	if (q.x < 0 || q.y < 0 || q.x >= int(u_sim_size.x) || q.y >= int(u_sim_size.y)) {
		return c_self * BOUNDARY_REFLECT;
	}
	if (cell_solid(q)) {
		return c_self;
	}
	return texelFetch(state_tex, q, 0).r;
}

bool neighbor_solid_or_oob(ivec2 q) {
	if (q.x < 0 || q.y < 0 || q.x >= int(u_sim_size.x) || q.y >= int(u_sim_size.y)) {
		return true;
	}
	return cell_solid(q);
}

vec4 step_pixel(ivec2 p) {
	vec4 s = texelFetch(state_tex, p, 0);
	float c = s.r;
	float pv = s.g;
	float foam = s.b;
	if (cell_solid(p)) {
		// CPU: prev = 0, foam = 0; after the curr/prev swap: curr = 0, prev = old curr.
		return vec4(0.0, c, 0.0, 1.0);
	}
	if (u_inject_armed > 0.5 && u_inject.w != 0.0) {
		vec2 rel = vec2(p) - u_inject.xy;
		rel.y /= Y_SCALE;
		float dist = length(rel);
		if (dist <= u_inject.z) {
			float t = 1.0 - dist / max(u_inject.z, 0.0001);
			float fall = t * t * (3.0 - 2.0 * t);
			float delta = u_inject.w * fall;
			c = clamp(c + delta, -MAX_ABS_WAVE, MAX_ABS_WAVE);
			pv = clamp(pv + delta * 0.82, -MAX_ABS_WAVE, MAX_ABS_WAVE);
			if (abs(u_inject.w) > 1.2) {
				foam = min(1.0, foam + 0.34 * fall);
			}
		}
	}
	float depth = cell_depth(p);
	float hl = neighbor_h(p + ivec2(-1, 0), c);
	float hr = neighbor_h(p + ivec2(1, 0), c);
	float hu = neighbor_h(p + ivec2(0, -1), c);
	float hd = neighbor_h(p + ivec2(0, 1), c);
	float hul = neighbor_h(p + ivec2(-1, -1), c);
	float hur = neighbor_h(p + ivec2(1, -1), c);
	float hdl = neighbor_h(p + ivec2(-1, 1), c);
	float hdr = neighbor_h(p + ivec2(1, 1), c);
	float d2x = (5.0 / 6.0) * (hl - 2.0 * c + hr)
		+ (1.0 / 12.0) * ((hul - 2.0 * hu + hur) + (hdl - 2.0 * hd + hdr));
	float d2y = (5.0 / 6.0) * (hu - 2.0 * c + hd)
		+ (1.0 / 12.0) * ((hul - 2.0 * hl + hdl) + (hur - 2.0 * hr + hdr));
	float laplacian = 0.3 * (d2x + Y_RATIO_SQ * d2y);
	float speed_sq = min(WAVE_SPEED * (SHALLOW_SPEED_FACTOR + (1.0 - SHALLOW_SPEED_FACTOR) * depth), 0.82);
	float next_h = clamp(DAMPING * (2.0 * c - DAMPING * pv + speed_sq * laplacian), -MAX_ABS_WAVE, MAX_ABS_WAVE);
	float vertical_speed = abs(next_h - c);
	float shore_boost = depth < 0.24 ? 1.45 : 1.0;
	float splash_energy = vertical_speed * shore_boost;
	bool near_solid = neighbor_solid_or_oob(p + ivec2(-1, 0)) || neighbor_solid_or_oob(p + ivec2(1, 0))
		|| neighbor_solid_or_oob(p + ivec2(0, -1)) || neighbor_solid_or_oob(p + ivec2(0, 1));
	if (near_solid) {
		splash_energy *= 1.85;
	}
	if (depth < 0.28) {
		splash_energy *= 1.30;
	}
	if (splash_energy > 0.105) {
		foam = min(1.0, foam + (splash_energy - 0.105) * 1.25);
	}
	foam *= 0.980;
	// Bottom sponge (Beach mode): soft absorbing band along the last 8 sim rows.
	float new_c = next_h;
	float new_p = c;
	int sh = int(u_sim_size.y);
	if (p.y >= sh - 8) {
		float t = float(p.y - (sh - 8)) / 8.0;
		float k = 1.0 - 0.34 * t * t;
		new_c *= k;
		new_p *= k;
	}
	// damp_non_sea_cells: river / pond / cenote / swamp keep the shared grid calm.
	vec4 fm = texelFetch(flow_tex, p * 2, 0);
	vec4 mm = view_meta(p);
	int style = int(round(fm.a * 5.0));
	float e = mm.b;
	float nf = foam;
	if (style == 4) {
		float dm = 0.968 + 0.022 * e;
		new_c *= dm;
		new_p *= dm;
		nf *= 0.78 + 0.14 * e;
		if (nf < 0.14 * (1.0 - e)) {
			nf = 0.0;
		}
	} else if (style == 2 || style == 3) {
		new_c *= 0.945;
		new_p *= 0.945;
		nf *= 0.65;
		if (nf < 0.22) {
			nf = 0.0;
		}
	} else if (style == 5) {
		new_c *= 0.90;
		new_p *= 0.90;
		nf = 0.0;
	}
	return vec4(new_c, new_p, nf, 1.0);
}

vec4 pack_pixel(ivec2 p) {
	vec4 s = texelFetch(state_tex, p, 0);
	if (cell_solid(p)) {
		return vec4(128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 0.0);
	}
	float c = s.r;
	float foam = s.b;
	float hl = neighbor_h(p + ivec2(-1, 0), c);
	float hr = neighbor_h(p + ivec2(1, 0), c);
	float hu = neighbor_h(p + ivec2(0, -1), c);
	float hd = neighbor_h(p + ivec2(0, 1), c);
	float dh_dx = (hr - hl) * 0.5;
	float dh_dy = (hd - hu) * 0.5;
	float r = 0.5 + clamp(c / 3.0, -0.5, 0.5);
	float g = 0.5 + clamp(dh_dx * 0.45, -0.5, 0.5);
	float b = 0.5 + clamp(dh_dy * 0.45, -0.5, 0.5);
	return vec4(r, g, b, clamp(foam, 0.0, 1.0));
}

vec4 splat_pixel(ivec2 p) {
	vec4 s = texelFetch(state_tex, p, 0);
	if (cell_solid(p) || u_inject.w == 0.0) {
		return s;
	}
	vec2 rel = vec2(p) - u_inject.xy;
	rel.y /= Y_SCALE;
	float dist = length(rel);
	if (dist > u_inject.z) {
		return s;
	}
	float t = 1.0 - dist / max(u_inject.z, 0.0001);
	float fall = t * t * (3.0 - 2.0 * t);
	float delta = u_inject.w * fall;
	float c = clamp(s.r + delta, -MAX_ABS_WAVE, MAX_ABS_WAVE);
	float pv = clamp(s.g + delta * 0.82, -MAX_ABS_WAVE, MAX_ABS_WAVE);
	float foam = s.b;
	if (abs(u_inject.w) > 1.2) {
		foam = min(1.0, foam + 0.34 * fall);
	}
	return vec4(c, pv, foam, 1.0);
}

void fragment() {
	ivec2 p = ivec2(floor(UV * u_sim_size));
	ivec2 lim = ivec2(int(u_sim_size.x) - 1, int(u_sim_size.y) - 1);
	p = clamp(p, ivec2(0), lim);
	vec4 col;
	if (u_mode == 0) {
		col = step_pixel(p);
	} else if (u_mode == 1) {
		col = pack_pixel(p);
	} else {
		col = splat_pixel(p);
	}
	COLOR = col;
}
