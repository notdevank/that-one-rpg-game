class_name TsNoise
extends RefCounted
## Hand-rolled 2D gradient noise with analytic derivatives, anisotropic fBm sums and 1D
## value noise (port of crates/terrain_smooth/src/noise.rs). Pure functions of
## `(seed, coordinates)`.
##
## GDScript notes
## ---------------
## * `(a, b)` tuples return `Vector2(a, b)`; `(v, dx, dy)` triples return
##   `Vector3(v, dx, dy)`.
## * `seed` is the 64-bit signed bit pattern of the Rust `u64` seed.
## * `perlin2` / `perlin2_d` inline the hash (sharing the two x-corner mixes between the
##   y rows) — the same hashes as `TsHash.hash2(seed, xi, yi)`, ~2.15x faster in GDScript
##   than calling hash2 four times. Outputs match the Rust values (f64 vs f32 rounding).

const C1 := -7046029254386353131       # 0x9E37_79B9_7F4A_7C15
const C2 := -4417276706812531889       # 0xC2B2_AE3D_27D4_EB4F
const HA := -6884282663029611473       # 0xA076_1D64_78BD_642F
const M1 := -4658895280553007687       # 0xBF58_476D_1CE4_E5B9
const M2 := -7723592293110705685       # 0x94D0_49BB_1331_11EB
const SCALE := 1.5

## 16 evenly spaced unit gradients (x0, y0, x1, y1, ...) — `GRAD[(h & 15) * 2]`.
const GRAD := [
	1.0, 0.0,
	0.9238795, 0.38268343,
	0.70710677, 0.70710677,
	0.38268343, 0.9238795,
	0.0, 1.0,
	-0.38268343, 0.9238795,
	-0.70710677, 0.70710677,
	-0.9238795, 0.38268343,
	-1.0, 0.0,
	-0.9238795, -0.38268343,
	-0.70710677, -0.70710677,
	-0.38268343, -0.9238795,
	0.0, -1.0,
	0.38268343, -0.9238795,
	0.70710677, -0.70710677,
	0.9238795, -0.38268343,
]


static func fade(t: float) -> float:
	return t * t * t * (t * (t * 6.0 - 15.0) + 10.0)


static func fade_d(t: float) -> float:
	return 30.0 * t * t * (1.0 - t) * (1.0 - t)


## 2D gradient noise: value in about `[-1, 1]`.
static func perlin2(seed: int, x: float, y: float) -> float:
	var xf: float = floorf(x)
	var yf: float = floorf(y)
	var xi: int = int(xf)
	var yi: int = int(yf)
	var fx: float = x - xf
	var fy: float = y - yf
	var u: float = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0)
	var v: float = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0)
	# ---- shared x-corner hashes: mix64(seed ^ HA ^ xi*C1) --------------------------------
	var sy: int = seed ^ HA
	var hx0: int = sy ^ (xi * C1)
	hx0 = (hx0 ^ ((hx0 >> 30) & 0x3FFFFFFFF)) * M1
	hx0 = (hx0 ^ ((hx0 >> 27) & 0x1FFFFFFFFF)) * M2
	hx0 = hx0 ^ ((hx0 >> 31) & 0x1FFFFFFFF)
	var hx1: int = sy ^ ((xi + 1) * C1)
	hx1 = (hx1 ^ ((hx1 >> 30) & 0x3FFFFFFFF)) * M1
	hx1 = (hx1 ^ ((hx1 >> 27) & 0x1FFFFFFFFF)) * M2
	hx1 = hx1 ^ ((hx1 >> 31) & 0x1FFFFFFFF)
	var y0: int = yi * C2
	var y1: int = (yi + 1) * C2
	# ---- four corner hashes: mix64(hx ^ y*C2) ---------------------------------------------
	var r: int = hx0 ^ y0
	r = (r ^ ((r >> 30) & 0x3FFFFFFFF)) * M1
	r = (r ^ ((r >> 27) & 0x1FFFFFFFFF)) * M2
	var h0: int = r ^ ((r >> 31) & 0x1FFFFFFFF)
	r = hx1 ^ y0
	r = (r ^ ((r >> 30) & 0x3FFFFFFFF)) * M1
	r = (r ^ ((r >> 27) & 0x1FFFFFFFFF)) * M2
	var h1: int = r ^ ((r >> 31) & 0x1FFFFFFFF)
	r = hx0 ^ y1
	r = (r ^ ((r >> 30) & 0x3FFFFFFFF)) * M1
	r = (r ^ ((r >> 27) & 0x1FFFFFFFFF)) * M2
	var h2: int = r ^ ((r >> 31) & 0x1FFFFFFFF)
	r = hx1 ^ y1
	r = (r ^ ((r >> 30) & 0x3FFFFFFFF)) * M1
	r = (r ^ ((r >> 27) & 0x1FFFFFFFFF)) * M2
	var h3: int = r ^ ((r >> 31) & 0x1FFFFFFFF)
	var i0: int = (h0 & 15) * 2
	var i1: int = (h1 & 15) * 2
	var i2: int = (h2 & 15) * 2
	var i3: int = (h3 & 15) * 2
	var n00: float = GRAD[i0] * fx + GRAD[i0 + 1] * fy
	var n10: float = GRAD[i1] * (fx - 1.0) + GRAD[i1 + 1] * fy
	var n01: float = GRAD[i2] * fx + GRAD[i2 + 1] * (fy - 1.0)
	var n11: float = GRAD[i3] * (fx - 1.0) + GRAD[i3 + 1] * (fy - 1.0)
	var a: float = n00 + (n10 - n00) * u
	var b: float = n01 + (n11 - n01) * u
	return (a + (b - a) * v) * SCALE


## 2D gradient noise with analytic gradient: `Vector3(value, d/dx, d/dy)`.
static func perlin2_d(seed: int, x: float, y: float) -> Vector3:
	var xf: float = floorf(x)
	var yf: float = floorf(y)
	var xi: int = int(xf)
	var yi: int = int(yf)
	var fx: float = x - xf
	var fy: float = y - yf
	var u: float = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0)
	var du: float = 30.0 * fx * fx * (1.0 - fx) * (1.0 - fx)
	var v: float = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0)
	var dv: float = 30.0 * fy * fy * (1.0 - fy) * (1.0 - fy)
	var sy: int = seed ^ HA
	var hx0: int = sy ^ (xi * C1)
	hx0 = (hx0 ^ ((hx0 >> 30) & 0x3FFFFFFFF)) * M1
	hx0 = (hx0 ^ ((hx0 >> 27) & 0x1FFFFFFFFF)) * M2
	hx0 = hx0 ^ ((hx0 >> 31) & 0x1FFFFFFFF)
	var hx1: int = sy ^ ((xi + 1) * C1)
	hx1 = (hx1 ^ ((hx1 >> 30) & 0x3FFFFFFFF)) * M1
	hx1 = (hx1 ^ ((hx1 >> 27) & 0x1FFFFFFFFF)) * M2
	hx1 = hx1 ^ ((hx1 >> 31) & 0x1FFFFFFFF)
	var y0: int = yi * C2
	var y1: int = (yi + 1) * C2
	var r: int = hx0 ^ y0
	r = (r ^ ((r >> 30) & 0x3FFFFFFFF)) * M1
	r = (r ^ ((r >> 27) & 0x1FFFFFFFFF)) * M2
	var h0: int = r ^ ((r >> 31) & 0x1FFFFFFFF)
	r = hx1 ^ y0
	r = (r ^ ((r >> 30) & 0x3FFFFFFFF)) * M1
	r = (r ^ ((r >> 27) & 0x1FFFFFFFFF)) * M2
	var h1: int = r ^ ((r >> 31) & 0x1FFFFFFFF)
	r = hx0 ^ y1
	r = (r ^ ((r >> 30) & 0x3FFFFFFFF)) * M1
	r = (r ^ ((r >> 27) & 0x1FFFFFFFFF)) * M2
	var h2: int = r ^ ((r >> 31) & 0x1FFFFFFFF)
	r = hx1 ^ y1
	r = (r ^ ((r >> 30) & 0x3FFFFFFFF)) * M1
	r = (r ^ ((r >> 27) & 0x1FFFFFFFFF)) * M2
	var h3: int = r ^ ((r >> 31) & 0x1FFFFFFFF)
	var i00: int = (h0 & 15) * 2
	var i10: int = (h1 & 15) * 2
	var i01: int = (h2 & 15) * 2
	var i11: int = (h3 & 15) * 2
	var g00x: float = GRAD[i00]
	var g00y: float = GRAD[i00 + 1]
	var g10x: float = GRAD[i10]
	var g10y: float = GRAD[i10 + 1]
	var g01x: float = GRAD[i01]
	var g01y: float = GRAD[i01 + 1]
	var g11x: float = GRAD[i11]
	var g11y: float = GRAD[i11 + 1]
	var fx1: float = fx - 1.0
	var fy1: float = fy - 1.0
	var n00: float = g00x * fx + g00y * fy
	var n10: float = g10x * fx1 + g10y * fy
	var n01: float = g01x * fx + g01y * fy1
	var n11: float = g11x * fx1 + g11y * fy1
	var a: float = n00 + (n10 - n00) * u
	var b: float = n01 + (n11 - n01) * u
	var value: float = a + (b - a) * v
	var da_dx: float = g00x + (g10x - g00x) * u + (n10 - n00) * du
	var db_dx: float = g01x + (g11x - g01x) * u + (n11 - n01) * du
	var d_dx: float = da_dx + (db_dx - da_dx) * v
	var da_dy: float = g00y + (g10y - g00y) * u
	var db_dy: float = g01y + (g11y - g01y) * u
	var d_dy: float = da_dy + (db_dy - da_dy) * v + (b - a) * dv
	return Vector3(value * SCALE, d_dx * SCALE, d_dy * SCALE)


## Fractal sum of gradient noise, normalised into about `[-1, 1]`.
static func fbm(seed: int, x: float, y: float, octaves: int, gain: float) -> float:
	var sum: float = 0.0
	var norm: float = 0.0
	var amp: float = 1.0
	var px: float = x
	var py: float = y
	for o in octaves:
		var s: int = seed + (o + 1) * C1
		sum += amp * perlin2(s, px, py)
		norm += amp
		px = px * 2.0 + 17.31
		py = py * 2.0 - 9.17
		amp *= gain
	return sum / norm


## Anisotropic fractal sum with analytic gradient wrt world `(x, y)`:
## returns `Vector3(value, d/dx, d/dy)`. `fx` / `fy` are the first-octave frequencies.
static func fbm2_d(seed: int, x: float, y: float, fx: float, fy: float, octaves: int, gain: float) -> Vector3:
	var sum: float = 0.0
	var gx: float = 0.0
	var gy: float = 0.0
	var norm: float = 0.0
	var amp: float = 1.0
	var f: float = 1.0
	var ox: float = 0.0
	var oy: float = 0.0
	for o in octaves:
		var s: int = seed + (o + 1) * C1
		var r: Vector3 = perlin2_d(s, x * fx * f + ox, y * fy * f + oy)
		sum += amp * r.x
		var k: float = amp * f
		gx += k * fx * r.y
		gy += k * fy * r.z
		norm += amp
		amp *= gain
		f *= 2.0
		ox += 17.31
		oy -= 9.17
	var inv: float = 1.0 / norm
	return Vector3(sum * inv, gx * inv, gy * inv)


## Gradient-aligned, stacked-fade ridge/gully detail with analytic gradient:
## returns `Vector3(height_offset, d/dx, d/dy)`, normalised to roughly `[-1, 1]`.
static func gully_fbm(seed: int, x: float, y: float, fx: float, fy: float, octaves: int) -> Vector3:
	var sum: float = 0.0
	var gx: float = 0.0
	var gy: float = 0.0
	var norm: float = 0.0
	var amp: float = 1.0
	var f: float = 1.0
	var ox: float = 0.0
	var oy: float = 0.0
	var acc_gx: float = 0.0
	var acc_gy: float = 0.0
	for o in octaves:
		var s: int = seed + (o + 1) * C1
		var r: Vector3 = perlin2_d(s, x * fx * f + ox, y * fy * f + oy)
		var v: float = r.x
		var r_gx: float = r.y * fx * f
		var r_gy: float = r.z * fy * f
		var sgn: float = 1.0 if v >= 0.0 else -1.0
		var shaped: float = 1.0 - 2.0 * absf(v)
		var sh_gx: float = -2.0 * sgn * r_gx
		var sh_gy: float = -2.0 * sgn * r_gy
		var fde: float = 1.0
		if o > 0:
			var slope_weight: float = sqrt(acc_gx * acc_gx + acc_gy * acc_gy)
			var flat: float = 1.0 - _smoothstep((slope_weight - 0.03) / 0.09)
			var rg: float = sqrt(r_gx * r_gx + r_gy * r_gy)
			var align: float = 0.5
			if slope_weight > 1e-6 and rg > 1e-6:
				align = 0.5 + 0.5 * clampf((acc_gx * r_gx + acc_gy * r_gy) / (slope_weight * rg), -1.0, 1.0)
			fde = flat * align
		var w: float = amp * fde
		sum += w * shaped
		gx += w * sh_gx
		gy += w * sh_gy
		acc_gx += w * sh_gx
		acc_gy += w * sh_gy
		norm += amp
		amp *= 0.5
		f *= 2.0
		ox += 17.31
		oy -= 9.17
	var inv: float = (1.0 / norm) if norm > 0.0 else 0.0
	return Vector3(sum * inv, gx * inv, gy * inv)


## 1D smooth value noise in `[-1, 1]` (ramp edge wobble, strata waves, organic lips).
static func value1(seed: int, x: float) -> float:
	var xf: float = floorf(x)
	var xi: int = int(xf)
	var f: float = x - xf
	var u: float = f * f * f * (f * (f * 6.0 - 15.0) + 10.0)
	var a: float = TsHash.u64_to_signed_value(TsHash.hash2(seed, xi, 0))
	var b: float = TsHash.u64_to_signed_value(TsHash.hash2(seed, xi + 1, 0))
	return a + (b - a) * u


## Smoothstep on `[0, 1]` (noise.rs `smoothstep(t)`).
##
## NOTE: GDScript has a built-in global `smoothstep(from, to, weight)` with 3 arguments;
## inside this script the Rust 1-arg form lives in `_smoothstep` and is re-exported as
## `TsNoise.smoothstep(t)` for callers (always call it qualified: `TsNoise.smoothstep(x)`,
## never bare `smoothstep(x)` in GDScript — that resolves to the 3-arg built-in).
static func _smoothstep(t: float) -> float:
	if t <= 0.0:
		return 0.0
	if t >= 1.0:
		return 1.0
	return t * t * (3.0 - 2.0 * t)


## Smoothstep on `[0, 1]` — always call qualified: `TsNoise.smoothstep(t)`.
static func smoothstep(t: float) -> float:
	return _smoothstep(t)


static func lerp(a: float, b: float, t: float) -> float:
	return a + (b - a) * t
