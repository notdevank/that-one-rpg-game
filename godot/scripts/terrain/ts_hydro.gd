class_name TsHydro
extends RefCounted
## Deterministic multi-continent macro world generation and real downhill hydrology
## (port of crates/terrain_smooth/src/hydro.rs).
##
## Public surface
## --------------
## * `region_of(x, y) -> Vector2i`, `region_seed(world_seed, rx, ry) -> int`.
## * `MacroWorld.build(seed) -> MacroWorld` (expensive: generates one 256×256
##   macro region — the origin region of a `TsTerrain`).
## * `MacroWorld` fields mirror the Rust struct 1:1: `elev`, `erosion`, `rain`, `coast`,
##   `lake` (PackedByteArray 0/1), `flux`, `sediment`, `pv`, `cliffiness`, `caprock`,
##   `strata`, `coast_dist`, `river_dist`, `slope`, `precip_mm`, `water_table`,
##   `river_order` (PackedByteArray), `lake_kind` (PackedByteArray), `temp_q30`,
##   `temp_q70`, `moist_q33`, `moist_q67`, `valley`, `river_sources` (Array of RiverSource),
##   `river_mouths` (Array of RiverMouth), `river_seg_count`, `river_sinuosity`,
##   `ocean_cells`, `lake_cells`.
## * Query methods take **region-local** coordinates in `[-5120, 5120]`:
##   `elev_at`, `erosion_at`, `rain_at`, `sediment_at`, `pv_at`, `cliffiness_at`,
##   `caprock_at`, `strata_at`, `coast_dist_at`, `slope_at`, `precip_mm_at`,
##   `water_table_at`, `river_dist_at`, `river_order_at`, `lake_kind_at`, `lip_at`,
##   `coast_signed_at`, `valley_at`, `is_lake_at`, `river_at(x, y) -> RiverSample`.
##   (`TsTerrain` converts world coordinates to region coordinates.)
## * `RiverSample` fields: `dist`, `half_w`, `norm`, `fx`, `fy` (default: 60, 0, 4, 0, 1).
## * `RiverSource` / `RiverMouth` are small classes with the Rust fields.
##
## GDScript notes
## --------------
## Rust `u64` seeds are GDScript `int` bit patterns; all `>>` in hashing are logical
## shifts (see TsHash). Arrays that Rust stores as `Vec<f32>` are `PackedFloat32Array`
## (f32 storage, like Rust). `is_lake_at` uses the cell containing the point, like Rust.
## `chamfer_distance`, `blur3x3`, `quantile_sorted`, `sample_grid` are also exposed as
## statics because the Rust unit tests exercise them indirectly.

const Hash := preload("res://scripts/terrain/ts_hash.gd")
const N := preload("res://scripts/terrain/ts_noise.gd")

const MACRO_N := 256
const MACRO_CELL := 40.0
const WORLD_HALF := 5120.0
const REGION_SPAN := 10240.0
const REGION_BORDER := 900.0
const REGION_CORE := 200.0
const SEAM_ELEV := -0.55
const REGION_SEED_SALT := 1380390729   # 0x5245_4749
const R_BUCKET := 96.0
const RIVER_FLUX_MIN := 90.0
const R_W_MAX := 44.0
const R_W_MIN := 1.9
const STREAM_POWER_M := 0.45
const C1 := -7046029254386353131       # 0x9E37_79B9_7F4A_7C15


## Macro seed of region `(rx, ry)`: origin keeps the bare world seed.
static func region_seed(world_seed: int, rx: int, ry: int) -> int:
	if rx == 0 and ry == 0:
		return world_seed
	return Hash.hash3(world_seed, rx, ry, REGION_SEED_SALT)


## Region index containing world point `(x, y)`.
static func region_of(x: float, y: float) -> Vector2i:
	return Vector2i(
		int(floorf((x + WORLD_HALF) / REGION_SPAN)),
		int(floorf((y + WORLD_HALF) / REGION_SPAN)))


## Two-pass chamfer distance (px) — `MacroWorld.chamfer_distance` (Rust `chamfer_distance`).
static func chamfer_distance(mask: PackedByteArray, n: int, cell: float) -> PackedFloat32Array:
	return MacroWorld.chamfer_distance(mask, n, cell)


## Linear-interpolated quantile of a sorted array (Rust `quantile_sorted`).
static func quantile_sorted(sorted: PackedFloat32Array, q: float) -> float:
	return MacroWorld.quantile_sorted(sorted, q)


## 3×3 separable blur pass (Rust `blur3x3`).
static func blur3x3(src: PackedFloat32Array, n: int) -> PackedFloat32Array:
	return MacroWorld.blur3x3(src, n)


## Bilinear sample of a macro grid at region-local `(x, y)` (outside -> `outside`).
static func sample_grid(arr: PackedFloat32Array, x: float, y: float, outside: float) -> float:
	return MacroWorld.sample_grid(arr, x, y, outside)


## Bilinear sample of a byte grid (outside -> `outside`).
static func sample_grid_u8(arr: PackedByteArray, x: float, y: float, outside: int) -> float:
	return MacroWorld.sample_grid_u8(arr, x, y, outside)


## Multi-octave fBm normalised into `0..=1` from pure gradient noise.
static func fbm01(seed: int, x: float, y: float, freq: float, octaves: int, gain: float) -> float:
	return MacroWorld.fbm01(seed, x, y, freq, octaves, gain)


## Query result for river hydrology at any world pixel `(x, y)`.
class RiverSample:
	extends RefCounted
	var dist: float = 60.0
	var half_w: float = 0.0
	var norm: float = 4.0
	var fx: float = 0.0
	var fy: float = 1.0

	func _init(p_dist: float = 60.0, p_half_w: float = 0.0, p_norm: float = 4.0, p_fx: float = 0.0, p_fy: float = 1.0) -> void:
		dist = p_dist
		half_w = p_half_w
		norm = p_norm
		fx = p_fx
		fy = p_fy


## One headwater where a river chain starts.
class RiverSource:
	extends RefCounted
	var x: float = 0.0
	var y: float = 0.0
	var flux: float = 0.0
	var half_w: float = 0.0
	var elev: float = 0.0
	var max_half_w: float = 0.0
	var length: float = 0.0
	var reaches_sea: bool = false


## One river mouth where a chain reaches the open sea (estuary).
class RiverMouth:
	extends RefCounted
	var x: float = 0.0
	var y: float = 0.0
	var dir_x: float = 0.0
	var dir_y: float = 0.0
	var half_w_shore: float = 0.0
	var half_w_mouth: float = 0.0
	var length: float = 0.0
	var flux: float = 0.0
	var sea_dist: float = 0.0
	var shore_x: float = 0.0
	var shore_y: float = 0.0
	var land_x: float = 0.0
	var land_y: float = 0.0
	var half_w_upstream: float = 0.0


## One vertex of a river polyline under construction.
class _Vtx:
	extends RefCounted
	var x: float
	var y: float
	var hw: float
	var vw: float
	var vs: float
	var flat: float
	var lip: float

	func _init(p_x: float = 0.0, p_y: float = 0.0, p_hw: float = 0.0, p_vw: float = 0.0, p_vs: float = 0.0, p_flat: float = 0.0, p_lip: float = 0.0) -> void:
		x = p_x
		y = p_y
		hw = p_hw
		vw = p_vw
		vs = p_vs
		flat = p_flat
		lip = p_lip

	static func lerp_v(a: _Vtx, b: _Vtx, t: float) -> _Vtx:
		return _Vtx.new(
			a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t,
			a.hw + (b.hw - a.hw) * t, a.vw + (b.vw - a.vw) * t,
			a.vs + (b.vs - a.vs) * t, a.flat + (b.flat - a.flat) * t,
			a.lip + (b.lip - a.lip) * t)


## Binary min-heap of (elev f32, index u32), ordered by (elev asc, index asc) — matches
## Rust's `BinaryHeap<HeapItem>` with its reversed `Ord`.
class _MinHeap:
	extends RefCounted
	var keys: PackedFloat32Array = PackedFloat32Array()
	var ids: PackedInt32Array = PackedInt32Array()
	var out_e: float = 0.0
	var out_i: int = 0

	func size() -> int:
		return ids.size()

	func push(e: float, i: int) -> void:
		var n: int = ids.size()
		keys.append(e)
		ids.append(i)
		var c: int = n
		while c > 0:
			var p: int = (c - 1) >> 1
			var ke: float = keys[c]
			var ki: int = ids[c]
			var pe: float = keys[p]
			var pi: int = ids[p]
			if ke > pe or (ke == pe and ki >= pi):
				break
			keys[c] = pe
			ids[c] = pi
			keys[p] = ke
			ids[p] = ki
			c = p

	## Pop into `out_e` / `out_i`; returns false when empty.
	func pop() -> bool:
		var n: int = ids.size()
		if n == 0:
			return false
		out_e = keys[0]
		out_i = ids[0]
		var le: float = keys[n - 1]
		var li: int = ids[n - 1]
		keys.resize(n - 1)
		ids.resize(n - 1)
		if n > 1:
			keys[0] = le
			ids[0] = li
			var m: int = n - 1
			var c: int = 0
			while true:
				var l: int = c * 2 + 1
				if l >= m:
					break
				var r: int = l + 1
				var best: int = l
				if r < m:
					var rl: bool = keys[r] < keys[l] or (keys[r] == keys[l] and ids[r] < ids[l])
					if rl:
						best = r
				var bc: bool = keys[best] < keys[c] or (keys[best] == keys[c] and ids[best] < ids[c])
				if not bc:
					break
				var te: float = keys[c]
				var ti: int = ids[c]
				keys[c] = keys[best]
				ids[c] = ids[best]
				keys[best] = te
				ids[best] = ti
				c = best
		return true


## Precomputed deterministic multi-continent world + real downhill hydrology.
class MacroWorld:
	extends RefCounted

	## Multi-octave fBm normalised into `0..=1` from pure gradient noise.
	static func fbm01(seed: int, x: float, y: float, freq: float, octaves: int, gain: float) -> float:
		var sum: float = 0.0
		var amp: float = 1.0
		var norm: float = 0.0
		var f: float = freq
		var ox: float = 0.0
		var oy: float = 0.0
		for o in octaves:
			var s: int = seed ^ ((o + 1) * C1)
			sum += amp * N.perlin2(s, x * f + ox, y * f + oy)
			norm += amp
			amp *= gain
			f *= 2.0
			ox += 17.31
			oy -= 9.17
		if norm > 0.0:
			return clampf(0.5 + 0.5 * (sum / norm), 0.0, 1.0)
		return 0.5


	## Two-pass chamfer distance (`px`) from every macro cell to the nearest `mask` cell.
	static func chamfer_distance(mask: PackedByteArray, n: int, cell: float) -> PackedFloat32Array:
		var inf: float = 1.0e9
		var orth: float = cell
		var diag: float = cell * sqrt(2.0)
		var d: PackedFloat32Array = PackedFloat32Array()
		d.resize(n * n)
		for idx in n * n:
			d[idx] = 0.0 if mask[idx] != 0 else inf
		for j in n:
			for i in n:
				var idx: int = j * n + i
				var v: float = d[idx]
				if i > 0:
					v = minf(v, d[idx - 1] + orth)
				if j > 0:
					v = minf(v, d[idx - n] + orth)
					if i > 0:
						v = minf(v, d[idx - n - 1] + diag)
					if i + 1 < n:
						v = minf(v, d[idx - n + 1] + diag)
				d[idx] = v
		for jj in n:
			var j: int = n - 1 - jj
			for ii in n:
				var i: int = n - 1 - ii
				var idx: int = j * n + i
				var v: float = d[idx]
				if i + 1 < n:
					v = minf(v, d[idx + 1] + orth)
				if j + 1 < n:
					v = minf(v, d[idx + n] + orth)
					if i + 1 < n:
						v = minf(v, d[idx + n + 1] + diag)
					if i > 0:
						v = minf(v, d[idx + n - 1] + diag)
				d[idx] = v
		return d


	## Linear-interpolated quantile of a sorted array.
	static func quantile_sorted(sorted: PackedFloat32Array, q: float) -> float:
		var m: int = sorted.size()
		if m == 0:
			return 0.5
		var pos: float = clampf(q, 0.0, 1.0) * float(m - 1)
		var lo: int = int(floorf(pos))
		var hi: int = mini(lo + 1, m - 1)
		var f: float = pos - float(lo)
		return sorted[lo] + (sorted[hi] - sorted[lo]) * f


	## 3×3 separable `[1, 2, 1]` blur pass.
	static func blur3x3(src: PackedFloat32Array, n: int) -> PackedFloat32Array:
		var tmp: PackedFloat32Array = PackedFloat32Array()
		tmp.resize(n * n)
		for j in n:
			var row: int = j * n
			for i in n:
				var l: float = src[row + i - 1] if i > 0 else src[row + i]
				var c: float = src[row + i]
				var r: float = src[row + i + 1] if i + 1 < n else c
				tmp[row + i] = (l + 2.0 * c + r) * 0.25
		var out: PackedFloat32Array = PackedFloat32Array()
		out.resize(n * n)
		for j in n:
			var row: int = j * n
			for i in n:
				var u: float = tmp[(j - 1) * n + i] if j > 0 else tmp[row + i]
				var c: float = tmp[row + i]
				var dn: float = tmp[(j + 1) * n + i] if j + 1 < n else c
				out[row + i] = (u + 2.0 * c + dn) * 0.25
		return out


	## Bilinear sample of a macro grid at region-local `(x, y)` (outside -> `outside`).
	static func sample_grid(arr: PackedFloat32Array, x: float, y: float, outside: float) -> float:
		var gx: float = (x + WORLD_HALF) / MACRO_CELL - 0.5
		var gy: float = (y + WORLD_HALF) / MACRO_CELL - 0.5
		if gx < 0.0 or gy < 0.0 or gx >= float(MACRO_N - 1) or gy >= float(MACRO_N - 1):
			return outside
		var i: int = int(floorf(gx))
		var j: int = int(floorf(gy))
		var fx: float = gx - float(i)
		var fy: float = gy - float(j)
		var row: int = j * MACRO_N + i
		var a: float = arr[row]
		var b: float = arr[row + 1]
		var c: float = arr[row + MACRO_N]
		var d: float = arr[row + MACRO_N + 1]
		var l: float = a + (b - a) * fx
		var r: float = c + (d - c) * fx
		return l + (r - l) * fy


	## Bilinear sample of a byte grid.
	static func sample_grid_u8(arr: PackedByteArray, x: float, y: float, outside: int) -> float:
		var gx: float = (x + WORLD_HALF) / MACRO_CELL - 0.5
		var gy: float = (y + WORLD_HALF) / MACRO_CELL - 0.5
		if gx < 0.0 or gy < 0.0 or gx >= float(MACRO_N - 1) or gy >= float(MACRO_N - 1):
			return float(outside)
		var i: int = int(floorf(gx))
		var j: int = int(floorf(gy))
		var fx: float = gx - float(i)
		var fy: float = gy - float(j)
		var row: int = j * MACRO_N + i
		var a: float = float(arr[row])
		var b: float = float(arr[row + 1])
		var c: float = float(arr[row + MACRO_N])
		var d: float = float(arr[row + MACRO_N + 1])
		var l: float = a + (b - a) * fx
		var r: float = c + (d - c) * fx
		return l + (r - l) * fy


	## Sort `order` (indices) by `keys[index]` ascending/descending; ties broken by index
	## ascending (reproduces Rust's stable sort on an initially sorted index list).
	static func sort_indices(order: Array, keys: PackedFloat32Array, descending: bool) -> void:
		order.sort_custom(func(a: int, b: int) -> bool:
			var ka: float = keys[a]
			var kb: float = keys[b]
			if ka == kb:
				return a < b
			if descending:
				return ka > kb
			return ka < kb)


	# --- public grids (Rust fields) ---
	var elev: PackedFloat32Array = PackedFloat32Array()
	var erosion: PackedFloat32Array = PackedFloat32Array()
	var rain: PackedFloat32Array = PackedFloat32Array()
	var coast: PackedFloat32Array = PackedFloat32Array()
	var lake: PackedByteArray = PackedByteArray()
	var flux: PackedFloat32Array = PackedFloat32Array()
	var sediment: PackedFloat32Array = PackedFloat32Array()
	var pv: PackedFloat32Array = PackedFloat32Array()
	var cliffiness: PackedFloat32Array = PackedFloat32Array()
	var caprock: PackedFloat32Array = PackedFloat32Array()
	var strata: PackedFloat32Array = PackedFloat32Array()
	var coast_dist: PackedFloat32Array = PackedFloat32Array()
	var river_dist: PackedFloat32Array = PackedFloat32Array()
	var slope: PackedFloat32Array = PackedFloat32Array()
	var precip_mm: PackedFloat32Array = PackedFloat32Array()
	var water_table: PackedFloat32Array = PackedFloat32Array()
	var river_order: PackedByteArray = PackedByteArray()
	var lake_kind: PackedByteArray = PackedByteArray()
	var temp_q30: float = 0.0
	var temp_q70: float = 0.0
	var moist_q33: float = 0.0
	var moist_q67: float = 0.0
	var valley: PackedFloat32Array = PackedFloat32Array()
	var river_sources: Array = []
	var river_mouths: Array = []
	var river_seg_count: int = 0
	var river_sinuosity: float = 1.0
	var ocean_cells: int = 0
	var lake_cells: int = 0

	# --- river point / valley point storage (parallel arrays; Rust Vec<RiverPoint>) ---
	var rb_nx: int = 0
	var rb_ny: int = 0
	var rp_x: PackedFloat32Array = PackedFloat32Array()
	var rp_y: PackedFloat32Array = PackedFloat32Array()
	var rp_hw: PackedFloat32Array = PackedFloat32Array()
	var rp_fx: PackedFloat32Array = PackedFloat32Array()
	var rp_fy: PackedFloat32Array = PackedFloat32Array()
	var rp_prev: PackedInt32Array = PackedInt32Array()
	var rp_next: PackedInt32Array = PackedInt32Array()
	var rp_buckets: Array = []
	var vp_x: PackedFloat32Array = PackedFloat32Array()
	var vp_y: PackedFloat32Array = PackedFloat32Array()
	var vp_vw: PackedFloat32Array = PackedFloat32Array()
	var vp_vs: PackedFloat32Array = PackedFloat32Array()
	var vp_lip: PackedFloat32Array = PackedFloat32Array()
	var vp_buckets: Array = []

	# ---------------------------------------------------------------- query methods

	func elev_at(x: float, y: float) -> float:
		return sample_grid(elev, x, y, -0.35)

	func erosion_at(x: float, y: float) -> float:
		return sample_grid(erosion, x, y, 0.8)

	func rain_at(x: float, y: float) -> float:
		return sample_grid(rain, x, y, 0.7)

	func sediment_at(x: float, y: float) -> float:
		return clampf(sample_grid(sediment, x, y, 0.0), 0.0, 1.0)

	func pv_at(x: float, y: float) -> float:
		return clampf(sample_grid(pv, x, y, 0.5), 0.0, 1.0)

	func cliffiness_at(x: float, y: float) -> float:
		return clampf(sample_grid(cliffiness, x, y, 0.5), 0.0, 1.0)

	func caprock_at(x: float, y: float) -> float:
		return clampf(sample_grid(caprock, x, y, 0.5), 0.0, 1.0)

	func strata_at(x: float, y: float) -> float:
		return clampf(sample_grid(strata, x, y, 0.5), 0.0, 1.0)

	func coast_dist_at(x: float, y: float) -> float:
		return maxf(sample_grid(coast_dist, x, y, 0.0), 0.0)

	func slope_at(x: float, y: float) -> float:
		return clampf(sample_grid(slope, x, y, 0.0), 0.0, 1.0)

	func precip_mm_at(x: float, y: float) -> float:
		return maxf(sample_grid(precip_mm, x, y, 1200.0), 0.0)

	func water_table_at(x: float, y: float) -> float:
		return clampf(sample_grid(water_table, x, y, 0.0), 0.0, 1.0)

	func river_dist_at(x: float, y: float) -> float:
		return maxf(sample_grid(river_dist, x, y, 1.0e6), 0.0)

	func river_order_at(x: float, y: float) -> int:
		return clampi(int(round(sample_grid_u8(river_order, x, y, 0))), 0, 255)

	func lake_kind_at(x: float, y: float) -> int:
		return clampi(int(round(sample_grid_u8(lake_kind, x, y, 0))), 0, 255)

	## Signed coast scalar: `> 0` ocean/lake water, `-0.078..=0` golden beach, `< -0.078`
	## inland.
	func coast_signed_at(x: float, y: float) -> float:
		return -sample_grid(coast, x, y, -0.35)

	## Knickpoint / waterfall-lip strength `0..=1`.
	func lip_at(x: float, y: float) -> float:
		var bi: int = int(floorf((x + WORLD_HALF) / R_BUCKET))
		var bj: int = int(floorf((y + WORLD_HALF) / R_BUCKET))
		if bi < 0 or bj < 0 or bi >= rb_nx or bj >= rb_ny:
			return 0.0
		var best: float = 0.0
		var bucket: PackedInt32Array = vp_buckets[bj * rb_nx + bi]
		for vi in bucket:
			var lip: float = vp_lip[vi]
			if lip <= 0.0:
				continue
			var dx: float = x - vp_x[vi]
			var dy: float = y - vp_y[vi]
			var d2: float = dx * dx + dy * dy
			var reach: float = vp_vw[vi] * 0.55
			if d2 >= reach * reach:
				continue
			var w: float = 1.0 - sqrt(d2) / reach
			var s: float = w * w * (3.0 - 2.0 * w)
			best = maxf(best, lip * s)
		return clampf(best, 0.0, 1.0)

	## Valley carve strength (`0..1`) from the analytic river valley cross-sections.
	func valley_at(x: float, y: float) -> float:
		var bi: int = int(floorf((x + WORLD_HALF) / R_BUCKET))
		var bj: int = int(floorf((y + WORLD_HALF) / R_BUCKET))
		if bi < 0 or bj < 0 or bi >= rb_nx or bj >= rb_ny:
			return 0.0
		var best: float = 0.0
		var bucket: PackedInt32Array = vp_buckets[bj * rb_nx + bi]
		for vi in bucket:
			var vw: float = vp_vw[vi]
			var dx: float = x - vp_x[vi]
			var dy: float = y - vp_y[vi]
			var d2: float = dx * dx + dy * dy
			if d2 >= vw * vw:
				continue
			var t: float = 1.0 - sqrt(d2) / vw
			var v: float = vp_vs[vi] * t * sqrt(t)
			if v > best:
				best = v
		return best

	func is_lake_at(x: float, y: float) -> bool:
		var gx: int = int(floorf((x + WORLD_HALF) / MACRO_CELL))
		var gy: int = int(floorf((y + WORLD_HALF) / MACRO_CELL))
		if gx < 0 or gy < 0 or gx >= MACRO_N or gy >= MACRO_N:
			return false
		return lake[gy * MACRO_N + gx] != 0

	## Nearest river segment sample (fresh RiverSample; default when far from any).
	func river_at(x: float, y: float) -> RiverSample:
		var bi: int = int(floorf((x + WORLD_HALF) / R_BUCKET))
		var bj: int = int(floorf((y + WORLD_HALF) / R_BUCKET))
		if bi < 0 or bj < 0 or bi >= rb_nx or bj >= rb_ny:
			return RiverSample.new()
		var best_norm: float = 4.0
		var out: RiverSample = RiverSample.new()
		var bucket: PackedInt32Array = rp_buckets[bj * rb_nx + bi]
		var n_rp: int = rp_x.size()
		for pi in bucket:
			var px: float = rp_x[pi]
			var py: float = rp_y[pi]
			var hwp: float = rp_hw[pi]
			var dxp: float = x - px
			var dyp: float = y - py
			var cut: float = maxf(hwp * 0.94 + 15.0, hwp * 1.5) + 4.0
			if dxp * dxp + dyp * dyp > cut * cut:
				continue
			var prev: int = rp_prev[pi]
			if prev >= 0:
				var r: Array = _river_test(prev, pi, x, y, pi, best_norm)
				if r[0] < best_norm:
					best_norm = r[0]
					out = r[1]
			var next: int = rp_next[pi]
			if next >= 0 and next < n_rp:
				var r2: Array = _river_test(pi, next, x, y, pi, best_norm)
				if r2[0] < best_norm:
					best_norm = r2[0]
					out = r2[1]
		return out

	## One segment test of `river_at`; `p_idx` is the bucket point whose flow direction is
	## the fallback tangent. Returns [norm, RiverSample] (sample only when it beats
	## `best_norm`).
	func _river_test(ai: int, bi: int, x: float, y: float, p_idx: int, best_norm: float) -> Array:
		var ax: float = rp_x[ai]
		var ay: float = rp_y[ai]
		var bx: float = rp_x[bi]
		var by: float = rp_y[bi]
		var dx: float = bx - ax
		var dy: float = by - ay
		var l2: float = dx * dx + dy * dy
		var t: float = 0.0
		if l2 > 1e-6:
			t = clampf(((x - ax) * dx + (y - ay) * dy) / l2, 0.0, 1.0)
		var ex: float = x - (ax + dx * t)
		var ey: float = y - (ay + dy * t)
		var d: float = sqrt(ex * ex + ey * ey)
		var hwa: float = rp_hw[ai]
		var hw: float = hwa + (rp_hw[bi] - hwa) * t
		if hw <= 0.01:
			return [99.0, null]
		var norm: float = d / hw
		if norm >= best_norm:
			return [norm, null]
		var l: float = sqrt(l2)
		var fx: float = 0.0
		var fy: float = 1.0
		if l > 1e-4:
			fx = dx / l
			fy = dy / l
		else:
			fx = rp_fx[p_idx]
			fy = rp_fy[p_idx]
		return [norm, RiverSample.new(d, hw, norm, fx, fy)]

	# ---------------------------------------------------------------- build

	static func _sea(x: float, y: float, coast_blur: PackedFloat32Array) -> float:
		return -sample_grid(coast_blur, x, y, -0.35)

	static func _width_of(f: float, flux_span: float) -> float:
		var q: float = clampf((f - RIVER_FLUX_MIN) / flux_span, 0.0, 1.0)
		return clampf(R_W_MIN + (R_W_MAX - R_W_MIN) * pow(q, 0.7), R_W_MIN, R_W_MAX)

	## Generate a complex multi-continent world, rain-shadow moisture, lakes, and rivers.
	## NOTE: this is the expensive one-time generation (origin region ~ a few seconds in
	## GDScript; Rust does it in ~60-70 ms). Build it once per seed and cache it.
	@warning_ignore("integer_division")
	static func build(world_seed: int) -> MacroWorld:
		var rng := Hash.SplitMix64.new(world_seed ^ 6291337691976385870)   # 0x574F_524C_4447_454E
		var s_wx: int = rng.next_u64()
		var s_wy: int = rng.next_u64()
		var s_c1: int = rng.next_u64()
		var s_c2: int = rng.next_u64()
		var s_c3: int = rng.next_u64()
		var s_e1: int = rng.next_u64()
		var s_e2: int = rng.next_u64()
		var s_r1: int = rng.next_u64()
		var s_r2: int = rng.next_u64()
		var s_rc: int = rng.next_u64()
		var s_rain: int = rng.next_u64()
		var s_guide: int = rng.next_u64()
		var s_meander: int = rng.next_u64()
		var s_arch: int = rng.next_u64()
		var s_weird: int = rng.next_u64()
		var s_cliff: int = rng.next_u64()
		var s_cap: int = rng.next_u64()
		var s_strata: int = rng.next_u64()
		var s_lat: int = rng.next_u64()
		var s_lat2: int = rng.next_u64()

		var n: int = MACRO_N
		var cell: float = MACRO_CELL
		var wh: float = WORLD_HALF
		var total: int = n * n

		var cont_bias: float = (float(s_arch & 0xFF) / 255.0 - 0.5) * 0.14 + 0.04
		var tec_ang: float = (float((s_arch >> 8) & 0xFFFF) / 65535.0) * PI
		var tca: float = cos(tec_ang)
		var tsa: float = sin(tec_ang)
		var wind_ang: float = (float((s_arch >> 24) & 0xFFFF) / 65535.0) * TAU
		var wind_dx: float = cos(wind_ang)
		var wind_dy: float = sin(wind_ang)

		var raw_elev: PackedFloat32Array = PackedFloat32Array(); raw_elev.resize(total); raw_elev.fill(-0.4)
		var erosion: PackedFloat32Array = PackedFloat32Array(); erosion.resize(total); erosion.fill(0.5)
		var pv: PackedFloat32Array = PackedFloat32Array(); pv.resize(total); pv.fill(0.5)
		var cliffiness: PackedFloat32Array = PackedFloat32Array(); cliffiness.resize(total); cliffiness.fill(0.5)
		var caprock: PackedFloat32Array = PackedFloat32Array(); caprock.resize(total); caprock.fill(0.5)
		var strata: PackedFloat32Array = PackedFloat32Array(); strata.resize(total); strata.fill(0.5)
		var rain_init: PackedFloat32Array = PackedFloat32Array(); rain_init.resize(total); rain_init.fill(0.7)

		# 1. Multi-continent warped continentalness + tectonic ridge chains + wide plains.
		for j in n:
			var y: float = -wh + (float(j) + 0.5) * cell
			for i in n:
				var x: float = -wh + (float(i) + 0.5) * cell
				var idx: int = j * n + i
				var wx1: float = 980.0 * N.perlin2(s_wx, x * 0.00018 + 2.1, y * 0.00017 - 3.7)
				var wy1: float = 980.0 * N.perlin2(s_wy, x * 0.00017 - 4.3, y * 0.00019 + 1.9)
				var wx: float = wx1 + 310.0 * N.perlin2(s_wx ^ 0x77, (x + wx1) * 0.00062 - 1.4, (y + wy1) * 0.00058 + 4.3)
				var wy: float = wy1 + 310.0 * N.perlin2(s_wy ^ 0x77, (x + wx1) * 0.00058 + 3.2, (y + wy1) * 0.00065 - 2.6)
				var px: float = x + wx
				var py: float = y + wy
				var c: float = cont_bias \
					+ 0.78 * N.perlin2(s_c1, px * 0.00021 + 5.3, py * 0.00022 - 1.7) \
					+ 0.36 * N.perlin2(s_c2, px * 0.00058 - 2.9, py * 0.00055 + 6.4) \
					+ 0.17 * N.perlin2(s_c3, px * 0.00145 + 1.1, py * 0.00140 - 4.2)
				var er: float = clampf(0.50 \
					+ 0.56 * N.perlin2(s_e1, px * 0.00026 - 3.2, py * 0.00025 + 4.1) \
					+ 0.22 * N.perlin2(s_e2, px * 0.00084 + 7.1, py * 0.00079 - 5.3), 0.0, 1.0)
				erosion[idx] = er
				var tx: float = px * tca - py * tsa
				var ty: float = px * tsa + py * tca
				var r1: float = N.perlin2(s_r1, tx * 0.00038 + 1.7, ty * 0.00068 - 2.9)
				var r2: float = N.perlin2(s_r2, tx * 0.00095 - 4.5, ty * 0.00132 + 3.1)
				var r_cross: float = N.perlin2(s_rc, tx * 0.00064 - 2.1, ty * 0.00036 + 5.7)
				var ridge_main: float = 1.0 - (0.68 * absf(r1) + 0.32 * absf(r2))
				var ridge_cross: float = 1.0 - absf(r_cross)
				var ridge: float = maxf(ridge_main, ridge_cross * 0.84)
				var mtn_pow: float = maxf(1.0 - N._smoothstep((er - 0.24) / 0.34), 0.0)
				var re: float
				if c <= 0.0:
					re = clampf(c * 1.15, -0.9, -0.001)
				else:
					var inland: float = N._smoothstep(clampf(c / 0.22, 0.0, 1.0))
					var plain: float = 0.035 + 0.11 * pow(clampf(c, 0.0, 0.9), 1.45)
					var mtn: float = mtn_pow * inland * (0.20 + 0.74 * pow(clampf(ridge, 0.0, 1.0), 1.65))
					var foothills: float = (1.0 - mtn_pow) * inland * 0.055 * maxf(ridge - 0.50, 0.0)
					var guide: float = 0.048 * N.perlin2(s_guide, px * 0.00052 - 2.0, py * 0.00050 + 3.0) \
						+ 0.022 * N.perlin2(s_guide ^ 0xA1B2, px * 0.00125 + 6.0, py * 0.00118 - 4.0)
					re = clampf(plain + mtn + foothills + guide * inland, 0.003, 1.0)
				var edge_d: float = minf(wh - absf(x), wh - absf(y))
				var land: float = N._smoothstep((edge_d - REGION_CORE) / (REGION_BORDER - REGION_CORE))
				raw_elev[idx] = SEAM_ELEV + (re - SEAM_ELEV) * land
				var w: float = 0.72 * N.perlin2(s_weird, x * 0.00032 + 1.7, y * 0.00029 - 2.3) \
					+ 0.28 * N.perlin2(s_weird ^ 0x9E37, x * 0.00085 - 4.1, y * 0.00079 + 3.3)
				pv[idx] = clampf(1.0 - absf(3.0 * absf(w) - 2.0), 0.0, 1.0)
				cliffiness[idx] = fbm01(s_cliff, x, y, 0.00062, 3, 0.5)
				caprock[idx] = fbm01(s_cap, x, y, 0.00047, 2, 0.5)
				var st: float = 0.74 * N.perlin2(s_strata, x * 0.00038 + 3.4, y * 0.00034 - 4.8) \
					+ 0.26 * N.perlin2(s_strata ^ 0x57A7, x * 0.00092 - 2.2, y * 0.00088 + 5.4)
				strata[idx] = clampf(0.5 + 0.58 * st, 0.0, 1.0)
				if edge_d <= REGION_CORE:
					erosion[idx] = 0.8
					rain_init[idx] = 0.7
					pv[idx] = 0.5
					cliffiness[idx] = 0.5
					caprock[idx] = 0.5
					strata[idx] = 0.5

		# 3. Ocean & connected sea basins (flood fill from border sea cells + large enclosed).
		var ocean: PackedByteArray = PackedByteArray(); ocean.resize(total); ocean.fill(0)
		var stack: PackedInt32Array = PackedInt32Array()
		for i in n:
			for idx in [i, (n - 1) * n + i, i * n, i * n + (n - 1)]:
				if ocean[idx] == 0 and raw_elev[idx] <= 0.0:
					ocean[idx] = 1
					stack.append(idx)
		while stack.size() > 0:
			var idx: int = stack[stack.size() - 1]
			stack.remove_at(stack.size() - 1)
			var x: int = idx % n
			var y: int = idx / n
			if x + 1 < n:
				var ni: int = idx + 1
				if ocean[ni] == 0 and raw_elev[ni] <= 0.0:
					ocean[ni] = 1; stack.append(ni)
			if x - 1 >= 0:
				var ni: int = idx - 1
				if ocean[ni] == 0 and raw_elev[ni] <= 0.0:
					ocean[ni] = 1; stack.append(ni)
			if y + 1 < n:
				var ni: int = idx + n
				if ocean[ni] == 0 and raw_elev[ni] <= 0.0:
					ocean[ni] = 1; stack.append(ni)
			if y - 1 >= 0:
				var ni: int = idx - n
				if ocean[ni] == 0 and raw_elev[ni] <= 0.0:
					ocean[ni] = 1; stack.append(ni)
		# Promote large interior basins below sea level into inland seas.
		var sea_seen: PackedByteArray = ocean.duplicate()
		for start in total:
			if sea_seen[start] != 0 or raw_elev[start] > 0.0:
				continue
			var comp: PackedInt32Array = PackedInt32Array()
			var q: PackedInt32Array = PackedInt32Array([start])
			sea_seen[start] = 1
			while q.size() > 0:
				var u: int = q[q.size() - 1]
				q.remove_at(q.size() - 1)
				comp.append(u)
				var ux: int = u % n
				var uy: int = u / n
				for d in [[1, 0], [-1, 0], [0, 1], [0, -1]]:
					var nx: int = ux + int(d[0])
					var ny: int = uy + int(d[1])
					if nx >= 0 and ny >= 0 and nx < n and ny < n:
						var ni: int = ny * n + nx
						if sea_seen[ni] == 0 and raw_elev[ni] <= 0.0:
							sea_seen[ni] = 1
							q.append(ni)
			if comp.size() >= 140:
				for u in comp:
					ocean[u] = 1
		var ocean_cells: int = 0
		for idx in total:
			if ocean[idx] != 0:
				ocean_cells += 1

		# 3b. Chamfer distance (px) to the nearest ocean cell.
		var coast_dist: PackedFloat32Array = chamfer_distance(ocean, n, cell)

		# 3c. Pre-terrace thermal talus relaxation (two conservative passes).
		for _pass in 2:
			var src: PackedFloat32Array = raw_elev.duplicate()
			for j in range(1, n - 1):
				var y: float = -wh + (float(j) + 0.5) * cell
				for i in range(1, n - 1):
					var idx: int = j * n + i
					if ocean[idx] != 0 or raw_elev[idx] <= 0.0:
						continue
					var x: float = -wh + (float(i) + 0.5) * cell
					var edge_d: float = minf(wh - absf(x), wh - absf(y))
					if edge_d <= REGION_CORE:
						continue
					var sum: float = 0.0
					var cnt: float = 0.0
					for d in [[1, 0], [-1, 0], [0, 1], [0, -1]]:
						var u: int = (j + int(d[1])) * n + (i + int(d[0]))
						if ocean[u] != 0 or src[u] <= 0.0:
							continue
						sum += src[u]
						cnt += 1.0
					if cnt < 2.0:
						continue
					var mean: float = sum / cnt
					var delta: float = src[idx] - mean
					if absf(delta) > 0.008:
						raw_elev[idx] = src[idx] - 0.5 * delta

		# 3d. Central-difference slope of the smooth macro elevation, normalised.
		var slope: PackedFloat32Array = PackedFloat32Array(); slope.resize(total); slope.fill(0.0)
		for j in n:
			for i in n:
				var idx: int = j * n + i
				if ocean[idx] != 0:
					continue
				var il: int = maxi(i - 1, 0)
				var ir: int = mini(i + 1, n - 1)
				var ju: int = maxi(j - 1, 0)
				var jd: int = mini(j + 1, n - 1)
				var dx: float = (raw_elev[j * n + ir] - raw_elev[j * n + il]) / (float(maxi(ir - il, 1)) * cell)
				var dy: float = (raw_elev[jd * n + i] - raw_elev[ju * n + i]) / (float(maxi(jd - ju, 1)) * cell)
				var mag: float = sqrt(dx * dx + dy * dy)
				slope[idx] = clampf(mag / 0.0022, 0.0, 1.0)

		# 4. Priority-Flood depression filling.
		var filled: PackedFloat32Array = raw_elev.duplicate()
		var visited: PackedByteArray = ocean.duplicate()
		var heap := _MinHeap.new()
		for idx in total:
			if ocean[idx] != 0:
				filled[idx] = minf(raw_elev[idx], 0.0)
				heap.push(filled[idx], idx)
			elif idx % n == 0 or idx % n == n - 1 or idx / n == 0 or idx / n == n - 1:
				visited[idx] = 1
				filled[idx] = maxf(raw_elev[idx], 0.002)
				heap.push(filled[idx], idx)
		var DIRS: Array = [[1, 0, 1.0], [-1, 0, 1.0], [0, 1, 1.0], [0, -1, 1.0], [1, 1, 1.4142135], [-1, 1, 1.4142135], [1, -1, 1.4142135], [-1, -1, 1.4142135]]
		var parent: PackedInt32Array = PackedInt32Array(); parent.resize(total); parent.fill(-1)
		while heap.pop():
			var idx: int = heap.out_i
			var elev_v: float = heap.out_e
			var x: int = idx % n
			var y: int = idx / n
			for d in DIRS:
				var nx: int = x + int(d[0])
				var ny: int = y + int(d[1])
				if nx < 0 or ny < 0 or nx >= n or ny >= n:
					continue
				var ni: int = ny * n + nx
				if visited[ni] != 0:
					continue
				visited[ni] = 1
				parent[ni] = idx
				var min_e: float = elev_v + 0.0004
				if filled[ni] < min_e:
					filled[ni] = min_e
				heap.push(filled[ni], ni)

		# Only large deep basins become real inland lakes.
		var lake: PackedByteArray = PackedByteArray(); lake.resize(total); lake.fill(0)
		var lake_seen: PackedByteArray = PackedByteArray(); lake_seen.resize(total); lake_seen.fill(0)
		for start in total:
			if ocean[start] != 0 or lake_seen[start] != 0 or filled[start] - raw_elev[start] < 0.055:
				continue
			var comp: PackedInt32Array = PackedInt32Array()
			var q: PackedInt32Array = PackedInt32Array([start])
			lake_seen[start] = 1
			while q.size() > 0:
				var u: int = q[q.size() - 1]
				q.remove_at(q.size() - 1)
				comp.append(u)
				var ux: int = u % n
				var uy: int = u / n
				for d in [[1, 0], [-1, 0], [0, 1], [0, -1]]:
					var nx: int = ux + int(d[0])
					var ny: int = uy + int(d[1])
					if nx >= 0 and ny >= 0 and nx < n and ny < n:
						var ni: int = ny * n + nx
						if ocean[ni] == 0 and lake_seen[ni] == 0 and filled[ni] - raw_elev[ni] >= 0.032:
							lake_seen[ni] = 1
							q.append(ni)
			if comp.size() >= 24:
				for u in comp:
					lake[u] = 1
		var lake_cells: int = 0
		for idx in total:
			if lake[idx] != 0:
				lake_cells += 1

		# 4b. Upwind precipitation advection.
		var wind_len: float = maxf(sqrt(wind_dx * wind_dx + wind_dy * wind_dy), 1e-4)
		var wux: float = wind_dx / wind_len
		var wuy: float = wind_dy / wind_len
		var adv_order: Array = []
		adv_order.resize(total)
		var adv_keys: PackedFloat32Array = PackedFloat32Array()
		adv_keys.resize(total)
		for idx in total:
			adv_order[idx] = idx
			var cx: float = -wh + float(idx % n) * cell + 0.5 * cell
			var cy: float = -wh + float(idx / n) * cell + 0.5 * cell
			adv_keys[idx] = cx * wux + cy * wuy
		sort_indices(adv_order, adv_keys, false)
		var qh: PackedFloat32Array = PackedFloat32Array(); qh.resize(total); qh.fill(0.0)
		var precip_raw: PackedFloat32Array = PackedFloat32Array(); precip_raw.resize(total); precip_raw.fill(0.0)
		for idx in adv_order:
			var cx: float = -wh + float(idx % n) * cell + 0.5 * cell
			var cy: float = -wh + float(idx / n) * cell + 0.5 * cell
			var ux: float = cx - wux * cell
			var uy: float = cy - wuy * cell
			var q_up: float = clampf(sample_grid(qh, ux, uy, 0.0), 0.0, 1.0)
			var qc: float = q_up
			if ocean[idx] != 0 or lake[idx] != 0:
				qc += 0.12 * (1.0 - qc)
			else:
				qc += 0.06 * (1.0 - qc) * 0.6
			var e_up: float = sample_grid(filled, ux, uy, 0.0)
			var rise: float = maxf(filled[idx] - e_up, 0.0)
			var hold: float = 1.0 - 0.6 * maxf(filled[idx], 0.0)
			var p: float = qc * 0.06 + maxf(qc - hold, 0.0) + 1.4 * qc * rise
			qc = clampf(qc - p, 0.0, 1.0)
			qh[idx] = qc
			precip_raw[idx] = maxf(p, 0.0)
		var precip_blur: PackedFloat32Array = precip_raw
		for _b in 8:
			precip_blur = blur3x3(precip_blur, n)
		# Land-only precipitation quantiles.
		var land_p: PackedFloat32Array = PackedFloat32Array()
		for idx in total:
			var x: float = -wh + float(idx % n) * cell + 0.5 * cell
			var y: float = -wh + float(idx / n) * cell + 0.5 * cell
			var edge_d: float = minf(wh - absf(x), wh - absf(y))
			if ocean[idx] == 0 and lake[idx] == 0 and edge_d > REGION_CORE:
				land_p.append(precip_blur[idx])
		land_p.sort()
		var p_lo: float = land_p[0] if land_p.size() > 0 else 0.0
		var p_hi: float = land_p[land_p.size() - 1] if land_p.size() > 0 else 1.0
		var ln35: float = log(35.0)
		var rain_q: PackedFloat32Array = PackedFloat32Array(); rain_q.resize(total); rain_q.fill(0.0)
		var lp_len: int = land_p.size()
		for idx in total:
			var x: float = -wh + float(idx % n) * cell + 0.5 * cell
			var y: float = -wh + float(idx / n) * cell + 0.5 * cell
			var edge_d: float = minf(wh - absf(x), wh - absf(y))
			if edge_d <= REGION_CORE:
				rain_q[idx] = 0.7
				continue
			var p: float = precip_blur[idx]
			var q01: float = 0.5
			if lp_len > 1 and p_hi > p_lo:
				var lo_b: int = 0
				var hi_b: int = lp_len
				while lo_b < hi_b:
					var mid: int = (lo_b + hi_b) / 2
					if land_p[mid] < p:
						lo_b = mid + 1
					else:
						hi_b = mid
				var below: int = lo_b
				var lo_a: int = 0
				var hi_a: int = lp_len
				while lo_a < hi_a:
					var mid: int = (lo_a + hi_a) / 2
					if land_p[mid] <= p:
						lo_a = mid + 1
					else:
						hi_a = mid
				var above: int = lo_a
				q01 = clampf(0.5 * float(below + above) / float(lp_len), 0.0, 1.0)
			rain_q[idx] = q01
		# Coarse 16×16 rank-quantile moisture field, 4 blur passes, bilinear upsample.
		var cn: int = 16
		var block: int = n / cn
		var coarse: PackedFloat32Array = PackedFloat32Array(); coarse.resize(cn * cn); coarse.fill(0.0)
		for cy in cn:
			for cx in cn:
				var acc: float = 0.0
				for dy in block:
					var row: int = (cy * block + dy) * n + cx * block
					for dx in block:
						acc += rain_q[row + dx]
				coarse[cy * cn + cx] = acc / float(block * block)
		for _b in 4:
			coarse = blur3x3(coarse, cn)
		var rain_smooth: PackedFloat32Array = PackedFloat32Array(); rain_smooth.resize(total); rain_smooth.fill(0.0)
		var inv_block: float = 1.0 / float(block)
		for gy in n:
			var fy: float = clampf((float(gy) + 0.5) * inv_block - 0.5, 0.0, float(cn - 1))
			var y0: int = int(floorf(fy))
			var y1: int = mini(y0 + 1, cn - 1)
			var ty: float = fy - float(y0)
			for gx in n:
				var fx: float = clampf((float(gx) + 0.5) * inv_block - 0.5, 0.0, float(cn - 1))
				var x0: int = int(floorf(fx))
				var x1: int = mini(x0 + 1, cn - 1)
				var tx: float = fx - float(x0)
				var a: float = coarse[y0 * cn + x0] + (coarse[y0 * cn + x1] - coarse[y0 * cn + x0]) * tx
				var b: float = coarse[y1 * cn + x0] + (coarse[y1 * cn + x1] - coarse[y1 * cn + x0]) * tx
				rain_smooth[gy * n + gx] = a + (b - a) * ty
		var precip_mm: PackedFloat32Array = PackedFloat32Array(); precip_mm.resize(total); precip_mm.fill(0.0)
		for idx in total:
			var x: float = -wh + float(idx % n) * cell + 0.5 * cell
			var y: float = -wh + float(idx / n) * cell + 0.5 * cell
			var edge_d: float = minf(wh - absf(x), wh - absf(y))
			if edge_d <= REGION_CORE:
				precip_mm[idx] = 100.0 * exp(0.7 * ln35)
				rain_smooth[idx] = 0.7
				continue
			precip_mm[idx] = 100.0 * exp(clampf(rain_smooth[idx], 0.0, 1.0) * ln35)
		var rain: PackedFloat32Array = rain_smooth

		# 5. D8 steepest-descent routing + Freeman p≈1.1 MFD accumulation + Strahler order.
		var order: Array = []
		for i in total:
			if ocean[i] == 0:
				order.append(i)
		sort_indices(order, filled, true)
		var flux: PackedFloat32Array = PackedFloat32Array(); flux.resize(total); flux.fill(0.0)
		var flow_to: PackedInt32Array = PackedInt32Array(); flow_to.resize(total); flow_to.fill(-1)
		var river_order: PackedByteArray = PackedByteArray(); river_order.resize(total); river_order.fill(0)
		var MFD_P: float = 1.1
		var wgt: PackedFloat32Array = PackedFloat32Array([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
		for idx in order:
			var x: int = idx % n
			var y: int = idx / n
			var best: int = parent[idx]
			var best_slope: float = 0.0
			var e0: float = filled[idx]
			for d in DIRS:
				var nx: int = x + int(d[0])
				var ny: int = y + int(d[1])
				if nx < 0 or ny < 0 or nx >= n or ny >= n:
					continue
				var ni: int = ny * n + nx
				var sl: float = (e0 - filled[ni]) / float(d[2])
				if sl > best_slope:
					best_slope = sl
					best = ni
			flow_to[idx] = best
			var mtn: float = N._smoothstep((raw_elev[idx] - 0.30) / 0.18) * (1.0 - N._smoothstep((erosion[idx] - 0.30) / 0.24))
			flux[idx] += rain[idx] * (1.0 + 5.0 * mtn)
			var wsum: float = 0.0
			for di in 8:
				var d: Array = DIRS[di]
				var nx: int = x + int(d[0])
				var ny: int = y + int(d[1])
				wgt[di] = 0.0
				if nx < 0 or ny < 0 or nx >= n or ny >= n:
					continue
				var ni: int = ny * n + nx
				var drop: float = e0 - filled[ni]
				if drop > 1e-7:
					var wv: float = pow(drop / float(d[2]), MFD_P)
					wgt[di] = wv
					wsum += wv
			if wsum > 1e-12:
				var f: float = flux[idx]
				for di in 8:
					if wgt[di] <= 0.0:
						continue
					var d: Array = DIRS[di]
					var ni: int = (y + int(d[1])) * n + (x + int(d[0]))
					if ocean[ni] == 0:
						flux[ni] += f * wgt[di] / wsum
			elif best >= 0 and ocean[best] == 0:
				flux[best] += flux[idx]
			var c: int = maxi(river_order[idx], 1)
			river_order[idx] = c
			if best >= 0:
				var pidx: int = best
				if ocean[pidx] == 0:
					var po: int = river_order[pidx]
					if po == 0 or po < c:
						river_order[pidx] = c
					elif po == c:
						river_order[pidx] = mini(c + 1, 255)

		# Calibrate the width law.
		var land_flux: PackedFloat32Array = PackedFloat32Array()
		for i in total:
			if ocean[i] == 0 and lake[i] == 0:
				land_flux.append(flux[i])
		land_flux.sort()
		var flux_p995: float = quantile_sorted(land_flux, 0.995)
		var flux_span: float = maxf(flux_p995 - RIVER_FLUX_MIN, 1.0)

		# 5b. Sediment / deposition signal.
		var sediment: PackedFloat32Array = PackedFloat32Array(); sediment.resize(total); sediment.fill(0.0)
		var flux_max_all: float = 1.0
		for i in total:
			if flux[i] > flux_max_all:
				flux_max_all = flux[i]
		var ln_flux_max: float = maxf(log(1.0 + flux_max_all), 1e-4)
		for j in n:
			for i in n:
				var idx: int = j * n + i
				if ocean[idx] != 0 or lake[idx] != 0:
					continue
				var x: float = -wh + (float(i) + 0.5) * cell
				var y: float = -wh + (float(j) + 0.5) * cell
				var edge_d: float = minf(wh - absf(x), wh - absf(y))
				if edge_d <= REGION_CORE:
					continue
				var e0: float = filled[idx]
				var sl_max: float = 0.0
				for d in DIRS:
					var nx: int = i + int(d[0])
					var ny: int = j + int(d[1])
					if nx < 0 or ny < 0 or nx >= n or ny >= n:
						continue
					var ni: int = ny * n + nx
					var drop: float = (e0 - filled[ni]) / float(d[2])
					if drop > sl_max:
						sl_max = drop
				var acc: float = clampf(log(1.0 + flux[idx]) / ln_flux_max, 0.0, 1.0)
				var gentle: float = 1.0 - N._smoothstep((sl_max - 0.0015) / 0.006)
				var alluvial: float = acc * gentle
				var er: float = erosion[idx]
				var talus: float = N._smoothstep((sl_max - 0.004) / 0.012) * clampf(1.0 - er, 0.0, 1.0)
				sediment[idx] = clampf(alluvial * 0.85 + talus * 0.55, 0.0, 1.0)
		var sediment_blur: PackedFloat32Array = sediment.duplicate()
		for j in range(1, n - 1):
			for i in range(1, n - 1):
				var idx: int = j * n + i
				sediment_blur[idx] = (sediment[idx] * 4.0 + sediment[idx - 1] + sediment[idx + 1] + sediment[idx - n] + sediment[idx + n]) * 0.125
		for j in n:
			for i in n:
				var idx: int = j * n + i
				var x: float = -wh + (float(i) + 0.5) * cell
				var y: float = -wh + (float(j) + 0.5) * cell
				var edge_d: float = minf(wh - absf(x), wh - absf(y))
				if ocean[idx] != 0 or lake[idx] != 0 or edge_d <= REGION_CORE:
					sediment_blur[idx] = 0.0

		# 6. River network.
		var active: PackedByteArray = PackedByteArray(); active.resize(total); active.fill(0)
		for i in total:
			if ocean[i] == 0 and lake[i] == 0 and flux[i] >= RIVER_FLUX_MIN:
				active[i] = 1
		var ups: PackedInt32Array = PackedInt32Array(); ups.resize(total); ups.fill(0)
		for v in total:
			if active[v] != 0:
				var d: int = flow_to[v]
				if d >= 0 and active[d] != 0:
					ups[d] += 1
		var heads: Array = []
		for v in total:
			if active[v] == 0 or ups[v] != 0:
				continue
			var i: int = v % n
			var j: int = v / n
			var lake_fed: bool = false
			for d in [[-1, -1], [0, -1], [1, -1], [-1, 0], [1, 0], [-1, 1], [0, 1], [1, 1]]:
				var ni: int = i + int(d[0])
				var nj: int = j + int(d[1])
				if ni >= 0 and nj >= 0 and ni < n and nj < n:
					var u: int = nj * n + ni
					if (lake[u] != 0 or ocean[u] != 0) and flow_to[u] == v:
						lake_fed = true
			if not lake_fed:
				heads.append(v)
		sort_indices(heads, flux, true)

		# 6a. Stream-power knickpoint lips.
		var sp_sum: float = 0.0
		var drop_sum: float = 0.0
		for v in total:
			if active[v] == 0:
				continue
			var d: int = flow_to[v]
			if d < 0 or active[d] == 0:
				continue
			var dx: int = d % n - v % n
			var dy: int = d / n - v / n
			var dist: float = 1.4142135 if (dx != 0 and dy != 0) else 1.0
			sp_sum += pow(maxf(flux[v], 1.0), -STREAM_POWER_M) * dist
			drop_sum += maxf(filled[v] - filled[d], 0.0)
		var k_sp: float = float(drop_sum / sp_sum) if sp_sum > 1e-9 else 0.0
		var cell_lip: PackedFloat32Array = PackedFloat32Array(); cell_lip.resize(total); cell_lip.fill(0.0)
		for v in total:
			if active[v] == 0 or filled[v] <= 0.18:
				continue
			var lip: float = 0.0
			var d: int = flow_to[v]
			if d >= 0 and active[d] != 0:
				var dx: int = d % n - v % n
				var dy: int = d / n - v / n
				var dist: float = 1.4142135 if (dx != 0 and dy != 0) else 1.0
				var actual: float = maxf(filled[v] - filled[d], 0.0)
				var exp_v: float = k_sp * pow(maxf(flux[v], 1.0), -STREAM_POWER_M) * dist
				var ratio: float = actual / maxf(exp_v, 1e-5)
				if actual > 0.004 and ratio > 1.9:
					lip = clampf((ratio - 1.9) / 2.6, 0.0, 1.0)
				for band in [0.30, 0.40, 0.52, 0.82]:
					if filled[v] >= band and filled[d] < band:
						lip = maxf(lip, 0.88)
			var band_v: float = 1.0 - clampf(absf(strata[v] - 0.50) / 0.022, 0.0, 1.0)
			if filled[v] > 0.24 and band_v > 0.0:
				lip = maxf(lip, 0.55 + 0.35 * band_v)
			cell_lip[v] = clampf(lip, 0.0, 1.0)

		# Relaxed node positions (kills D8 stair-stepping).
		var node_x: PackedFloat32Array = PackedFloat32Array(); node_x.resize(total); node_x.fill(0.0)
		var node_y: PackedFloat32Array = PackedFloat32Array(); node_y.resize(total); node_y.fill(0.0)
		for idx in total:
			var i: int = idx % n
			var j: int = idx / n
			var bx: float = -wh + (float(i) + 0.5) * cell
			var by: float = -wh + (float(j) + 0.5) * cell
			var jh: int = Hash.hash2(s_meander, i, j)
			var wx: float = 20.0 * N.perlin2(s_meander ^ 0x1234, bx * 0.0028 + 2.0, by * 0.0026 - 1.0)
			var wy: float = 20.0 * N.perlin2(s_meander ^ 0x5678, bx * 0.0026 - 3.0, by * 0.0029 + 4.0)
			node_x[idx] = bx + wx + (float(jh & 0xFF) / 255.0 - 0.5) * 8.0
			node_y[idx] = by + wy + (float((jh >> 8) & 0xFF) / 255.0 - 0.5) * 8.0
		for _pass in 2:
			var prev_x: PackedFloat32Array = node_x.duplicate()
			var prev_y: PackedFloat32Array = node_y.duplicate()
			for idx in total:
				if active[idx] == 0:
					continue
				var nxt: int = flow_to[idx]
				if nxt >= 0 and active[nxt] != 0:
					node_x[idx] = prev_x[idx] * 0.70 + prev_x[nxt] * 0.30
					node_y[idx] = prev_y[idx] * 0.70 + prev_y[nxt] * 0.30

		# 6b. Signed coast field (blurred).
		var coast_arr: PackedFloat32Array = PackedFloat32Array(); coast_arr.resize(total); coast_arr.fill(0.0)
		for idx in total:
			if ocean[idx] != 0 or lake[idx] != 0:
				coast_arr[idx] = -maxf(absf(filled[idx]), 0.02)
			else:
				coast_arr[idx] = maxf(raw_elev[idx], 0.002)
		var coast_blur: PackedFloat32Array = coast_arr.duplicate()
		for j in range(1, n - 1):
			for i in range(1, n - 1):
				var idx: int = j * n + i
				coast_blur[idx] = (coast_arr[idx] * 4.0 + coast_arr[idx - 1] + coast_arr[idx + 1] + coast_arr[idx - n] + coast_arr[idx + n]) * 0.125

		var rb_nx: int = int(ceil((wh * 2.0) / R_BUCKET)) + 1
		var rb_ny: int = rb_nx
		var rp_x: PackedFloat32Array = PackedFloat32Array()
		var rp_y: PackedFloat32Array = PackedFloat32Array()
		var rp_hw: PackedFloat32Array = PackedFloat32Array()
		var rp_fx: PackedFloat32Array = PackedFloat32Array()
		var rp_fy: PackedFloat32Array = PackedFloat32Array()
		var rp_prev: PackedInt32Array = PackedInt32Array()
		var rp_next: PackedInt32Array = PackedInt32Array()
		var rp_buckets: Array = []
		rp_buckets.resize(rb_nx * rb_ny)
		for i in rb_nx * rb_ny:
			rp_buckets[i] = PackedInt32Array()
		var vp_x: PackedFloat32Array = PackedFloat32Array()
		var vp_y: PackedFloat32Array = PackedFloat32Array()
		var vp_vw: PackedFloat32Array = PackedFloat32Array()
		var vp_vs: PackedFloat32Array = PackedFloat32Array()
		var vp_lip: PackedFloat32Array = PackedFloat32Array()
		var vp_buckets: Array = []
		vp_buckets.resize(rb_nx * rb_ny)
		for i in rb_nx * rb_ny:
			vp_buckets[i] = PackedInt32Array()
		var valley: PackedFloat32Array = PackedFloat32Array(); valley.resize(total); valley.fill(0.0)
		var river_sources: Array = []
		var river_mouths: Array = []
		var river_seg_count: int = 0
		var sin_num: float = 0.0
		var sin_den: float = 0.0
		var visited_r: PackedByteArray = PackedByteArray(); visited_r.resize(total); visited_r.fill(0)
		var STEP: float = 6.5

		for ci in heads.size():
			var head: int = heads[ci]
			if visited_r[head] != 0:
				continue
			var cells: PackedInt32Array = PackedInt32Array()
			var cur: int = head
			var end_kind: int = 0
			var end_cell: int = cur
			while true:
				visited_r[cur] = 1
				cells.append(cur)
				var nxt: int = flow_to[cur]
				if nxt < 0:
					break
				if ocean[nxt] != 0:
					end_kind = 1
					end_cell = nxt
					break
				if lake[nxt] != 0:
					end_kind = 2
					end_cell = nxt
					break
				if active[nxt] == 0:
					end_cell = nxt
					break
				if visited_r[nxt] != 0:
					end_kind = 3
					end_cell = nxt
					break
				cur = nxt
			# Coarse vertices.
			var verts: Array = []
			for k in cells.size():
				var c: int = cells[k]
				var pxx: float = node_x[c]
				var pyy: float = node_y[c]
				var f: float = flux[c]
				var hw: float = _width_of(f, flux_span)
				var flat: float = N._smoothstep((erosion[c] - 0.36) / 0.30)
				if k == 0:
					hw = minf(hw * 3.0 + 6.0, 24.0)
				elif k == 1:
					hw = minf(hw * 2.6 + 5.0, 19.0)
				elif k == 2:
					hw = minf(hw * 1.5 + 1.5, 12.0)
				var vw: float = minf(hw * (1.7 + 2.7 * flat) + 7.0 + 24.0 * flat, 182.0)
				var wn: float = clampf(hw / R_W_MAX, 0.0, 1.0)
				var vs: float = clampf(0.025 + 0.84 * pow(wn, 1.35) + 0.16 * flat * sqrt(wn), 0.025, 1.0)
				verts.append(_Vtx.new(pxx, pyy, hw, vw, vs, flat, cell_lip[c]))
			var last_cell: int = cells[cells.size() - 1]
			var lp_x: float = node_x[last_cell]
			var lp_y: float = node_y[last_cell]
			var last_hw: float = _width_of(flux[last_cell], flux_span)
			var last_flat: float = N._smoothstep((erosion[last_cell] - 0.36) / 0.30)
			if end_kind == 2:
				var ep_x: float = node_x[end_cell]
				var ep_y: float = node_y[end_cell]
				var ex: float = lp_x + (ep_x - lp_x) * 0.4
				var ey: float = lp_y + (ep_y - lp_y) * 0.4
				var vw2: float = minf(last_hw * (1.7 + 2.7 * last_flat) + 7.0 + 24.0 * last_flat, 182.0)
				var wn2: float = clampf(last_hw / R_W_MAX, 0.0, 1.0)
				var vs2: float = 0.45 * clampf(0.025 + 0.84 * pow(wn2, 1.35) + 0.16 * last_flat * sqrt(wn2), 0.025, 1.0)
				verts.append(_Vtx.new(ex, ey, last_hw * 1.25, vw2, vs2, last_flat, 0.0))
			elif end_kind == 3:
				var ep_x: float = node_x[end_cell]
				var ep_y: float = node_y[end_cell]
				var vw3: float = minf(last_hw * (1.7 + 2.7 * last_flat) + 7.0 + 24.0 * last_flat, 182.0)
				var wn3: float = clampf(last_hw / R_W_MAX, 0.0, 1.0)
				var vs3: float = clampf(0.025 + 0.84 * pow(wn3, 1.35) + 0.16 * last_flat * sqrt(wn3), 0.025, 1.0)
				verts.append(_Vtx.new(ep_x, ep_y, last_hw, vw3, vs3, last_flat, 0.0))
			if verts.size() < 2:
				continue
			# Chaikin subdivision ×2.
			for _sub in 2:
				var nv: Array = []
				nv.append(verts[0])
				for wi in verts.size() - 1:
					var va: _Vtx = verts[wi]
					var vb: _Vtx = verts[wi + 1]
					nv.append(_Vtx.new(
						va.x * 0.75 + vb.x * 0.25, va.y * 0.75 + vb.y * 0.25,
						va.hw * 0.75 + vb.hw * 0.25, va.vw * 0.75 + vb.vw * 0.25,
						va.vs * 0.75 + vb.vs * 0.25, va.flat * 0.75 + vb.flat * 0.25,
						va.lip * 0.75 + vb.lip * 0.25))
					nv.append(_Vtx.new(
						va.x * 0.25 + vb.x * 0.75, va.y * 0.25 + vb.y * 0.75,
						va.hw * 0.25 + vb.hw * 0.75, va.vw * 0.25 + vb.vw * 0.75,
						va.vs * 0.25 + vb.vs * 0.75, va.flat * 0.25 + vb.flat * 0.75,
						va.lip * 0.25 + vb.lip * 0.75))
				nv.append(verts[verts.size() - 1])
				verts = nv
			# Arc-length resample at a uniform ~6.5 px spacing.
			var cum: PackedFloat32Array = PackedFloat32Array()
			cum.append(0.0)
			for i in range(1, verts.size()):
				var a: _Vtx = verts[i - 1]
				var b: _Vtx = verts[i]
				cum.append(cum[i - 1] + sqrt((b.x - a.x) * (b.x - a.x) + (b.y - a.y) * (b.y - a.y)))
			var total_len: float = cum[cum.size() - 1]
			var n_seg: int = maxi(int(floorf(total_len / STEP)), 1)
			var samples: Array = []
			var vi: int = 0
			for m in n_seg + 1:
				var target: float = minf(float(m) * STEP, total_len)
				while vi + 1 < verts.size() - 1 and cum[vi + 1] < target:
					vi += 1
				var span: float = maxf(cum[vi + 1] - cum[vi], 1e-4)
				var t: float = clampf((target - cum[vi]) / span, 0.0, 1.0)
				samples.append(_Vtx.lerp_v(verts[vi], verts[vi + 1], t))
			var ns: int = samples.size()
			if ns < 2:
				continue
			# Base tangents, curvature & arc position for the meander pass.
			var cum_s: PackedFloat32Array = PackedFloat32Array(); cum_s.resize(ns); cum_s.fill(0.0)
			for i in range(1, ns):
				var a: _Vtx = samples[i - 1]
				var b: _Vtx = samples[i]
				cum_s[i] = cum_s[i - 1] + sqrt((b.x - a.x) * (b.x - a.x) + (b.y - a.y) * (b.y - a.y))
			var ang: PackedFloat32Array = PackedFloat32Array(); ang.resize(ns); ang.fill(0.0)
			for i in ns:
				var a: _Vtx = samples[0] if i == 0 else samples[i - 1]
				var b: _Vtx = samples[ns - 1] if i + 1 == ns else samples[i + 1]
				ang[i] = atan2(b.y - a.y, b.x - a.x)
			var curv: PackedFloat32Array = PackedFloat32Array(); curv.resize(ns); curv.fill(0.0)
			for i in range(1, ns):
				var da: float = ang[i] - ang[i - 1]
				while da > PI:
					da -= TAU
				while da < -PI:
					da += TAU
				curv[i] = absf(da) / maxf(cum_s[i] - cum_s[i - 1], 1.0)
			var kappa: PackedFloat32Array = PackedFloat32Array(); kappa.resize(ns); kappa.fill(0.0)
			for i in ns:
				var lo: int = maxi(i - 2, 0)
				var hi: int = mini(i + 2, ns - 1)
				var km: float = 0.0
				for kk in range(lo, hi + 1):
					km = maxf(km, curv[kk])
				kappa[i] = km
			var ph0: float = Hash.hash01(s_meander ^ 0xC0FF, ci, 7) * TAU
			var phi: float = 0.0
			var pts: Array = []
			var end_fade: float = 70.0 if end_kind == 1 else 22.0
			for i in ns:
				if i > 0:
					var ds: float = cum_s[i] - cum_s[i - 1]
					var ha: _Vtx = samples[i]
					var hb: _Vtx = samples[i - 1]
					var hw_m: float = 0.5 * (ha.hw + hb.hw)
					var lam: float = (180.0 + 15.0 * hw_m) * (0.85 + 0.30 * N.value1(s_meander ^ 0x9A11, cum_s[i] * 0.0030 + ph0 * 0.3 + float(ci)))
					phi += TAU * ds / lam
				var sw: _Vtx = samples[i]
				var lam_here: float = 180.0 + 15.0 * sw.hw
				var amp: float = minf(minf(0.12 * lam_here, 1.15 * sw.hw + 10.0), 80.0) * (0.22 + 0.78 * sw.flat)
				var damp: float = (1.0 - N._smoothstep((kappa[i] - 0.0018) / 0.0060)) \
					* N._smoothstep((cum_s[i] - 8.0) / 20.0) \
					* N._smoothstep((cum_s[ns - 1] - cum_s[i] - 6.0) / end_fade)
				var off: float = amp * damp * (sin(phi + ph0) + 0.32 * sin(2.35 * phi + 1.1 + ph0))
				var a2: _Vtx = samples[0] if i == 0 else samples[i - 1]
				var b2: _Vtx = samples[ns - 1] if i + 1 == ns else samples[i + 1]
				var tx: float = b2.x - a2.x
				var ty: float = b2.y - a2.y
				var tl: float = maxf(sqrt(tx * tx + ty * ty), 1e-4)
				pts.append(Vector2(sw.x - ty / tl * off, sw.y + tx / tl * off))
			# ---- Ocean mouths.
			var land_ns: int = ns
			var mouth_info: RiverMouth = null
			if end_kind == 1:
				var lx: float = pts[land_ns - 1].x
				var ly: float = pts[land_ns - 1].y
				var a3: Vector2 = pts[land_ns - 2] if land_ns >= 2 else Vector2(lx, ly - 1.0)
				var tlx: float = lx - a3.x
				var tly: float = ly - a3.y
				var tll: float = maxf(sqrt(tlx * tlx + tly * tly), 1e-4)
				tlx /= tll
				tly /= tll
				var epx: float = node_x[end_cell]
				var epy: float = node_y[end_cell]
				var fdx: float = epx - lp_x
				var fdy: float = epy - lp_y
				var fl: float = sqrt(fdx * fdx + fdy * fdy)
				if fl > 1e-3:
					fdx /= fl
					fdy /= fl
				else:
					fdx = tlx
					fdy = tly
				var dot: float = tlx * fdx + tly * fdy
				var bdx: float
				var bdy: float
				if dot > 0.3:
					var bx: float = tlx * 0.75 + fdx * 0.25
					var by: float = tly * 0.75 + fdy * 0.25
					var bl: float = maxf(sqrt(bx * bx + by * by), 1e-4)
					bdx = bx / bl
					bdy = by / bl
				else:
					bdx = tlx
					bdy = tly
				var hw_base: float = samples[land_ns - 1].hw
				var hw_mouth_t: float = minf(maxf(hw_base * 1.70, hw_base + 1.2), 64.0)
				var base_ext: float = minf(maxf(1.9 * hw_mouth_t, 36.0), 220.0)
				var angles: Array = [0.0, 18.0, -18.0, 36.0, -36.0, 55.0, -55.0, 75.0, -75.0, 95.0, -95.0, 115.0, -115.0]
				var chosen = null
				var best_alt = null
				var best_weak = null
				var last_resort = null
				for deg in angles:
					var rad: float = deg_to_rad(float(deg))
					var sx: float = bdx * cos(rad) - bdy * sin(rad)
					var sy: float = bdx * sin(rad) + bdy * cos(rad)
					var marg: float = 6.0
					var t_world: float = INF
					if sx > 1e-4:
						t_world = minf(t_world, (wh - marg - lx) / sx)
					elif sx < -1e-4:
						t_world = minf(t_world, (-wh + marg - lx) / sx)
					if sy > 1e-4:
						t_world = minf(t_world, (wh - marg - ly) / sy)
					elif sy < -1e-4:
						t_world = minf(t_world, (-wh + marg - ly) / sy)
					if t_world < 16.0:
						continue
					var t_shore: float = 0.0
					var found: bool = _sea(lx, ly, coast_blur) > 0.0
					if not found:
						var tt: float = 2.0
						var prev_t: float = 0.0
						while tt <= 420.0 and tt <= t_world:
							if _sea(lx + sx * tt, ly + sy * tt, coast_blur) > 0.0:
								found = true
								break
							prev_t = tt
							tt += 2.0
						if found:
							var lo_t: float = prev_t
							var hi_t: float = tt
							for _it in 7:
								var mid_t: float = 0.5 * (lo_t + hi_t)
								if _sea(lx + sx * mid_t, ly + sy * mid_t, coast_blur) > 0.0:
									hi_t = mid_t
								else:
									lo_t = mid_t
							t_shore = 0.5 * (lo_t + hi_t)
					if not found:
						continue
					var eff_ext: float = minf(base_ext, maxf(t_world - t_shore, 0.0))
					if eff_ext < 8.0:
						continue
					if last_resort == null:
						last_resort = [sx, sy, t_shore, t_shore + eff_ext, 0.0]
					var prx: float = -sy
					var pry: float = sx
					var t_lo2: float = t_shore + eff_ext
					var t_hi2: float = minf(t_lo2 + 560.0, t_world)
					var tt2: float = t_lo2
					var acc = null
					var alt = null
					var weak = null
					while tt2 <= t_hi2 + 1e-3:
						var ex2: float = lx + sx * tt2
						var ey2: float = ly + sy * tt2
						var c_end: float = _sea(ex2, ey2, coast_blur)
						var s1: float = _sea(ex2 + prx * hw_mouth_t, ey2 + pry * hw_mouth_t, coast_blur)
						var s2: float = _sea(ex2 - prx * hw_mouth_t, ey2 - pry * hw_mouth_t, coast_blur)
						var tm: float = t_shore + 0.5 * (tt2 - t_shore)
						var mx: float = lx + sx * tm
						var my: float = ly + sy * tm
						var s3: float = _sea(mx + prx * hw_mouth_t * 0.8, my + pry * hw_mouth_t * 0.8, coast_blur)
						var s4: float = _sea(mx - prx * hw_mouth_t * 0.8, my - pry * hw_mouth_t * 0.8, coast_blur)
						var sc: float = minf(minf(minf(c_end, s1), minf(s2, s3)), s4)
						if acc == null and c_end >= 0.030 and sc >= 0.020:
							acc = [tt2, sc]
						if c_end >= 0.024 and (alt == null or sc > alt[1]):
							alt = [tt2, sc]
						if c_end >= 0.014 and sc >= 0.002 and (weak == null or sc > weak[1]):
							weak = [tt2, sc]
						tt2 += 4.0
					if acc != null:
						chosen = [sx, sy, t_shore, acc[0], acc[1]]
						break
					if alt != null and (best_alt == null or alt[1] > best_alt[4]):
						best_alt = [sx, sy, t_shore, alt[0], alt[1]]
					if weak != null and (best_weak == null or weak[1] > best_weak[4]):
						best_weak = [sx, sy, t_shore, weak[0], weak[1]]
				var pick = chosen
				if pick == null:
					pick = best_alt
				if pick == null:
					pick = best_weak
				if pick == null:
					pick = last_resort
				if pick != null:
					var sx: float = pick[0]
					var sy: float = pick[1]
					var t_shore: float = pick[2]
					var t_end: float = pick[3]
					var last_land: float = -1.0
					var ts: float = t_shore
					var scan_lim: float = minf(t_shore + 64.0, t_end - 8.0)
					while ts <= scan_lim:
						if _sea(lx + sx * ts, ly + sy * ts, coast_blur) <= 0.0:
							last_land = ts
						ts += 2.0
					if last_land >= 0.0:
						var lo2: float = last_land
						var hi2: float = minf(last_land + 2.5, t_end)
						for _it in 7:
							var mid2: float = 0.5 * (lo2 + hi2)
							if _sea(lx + sx * mid2, ly + sy * mid2, coast_blur) > 0.0:
								hi2 = mid2
							else:
								lo2 = mid2
						t_shore = hi2
						var min_end: float = t_shore + base_ext
						var ex3: float = lx + sx * min_end
						var ey3: float = ly + sy * min_end
						if t_end < min_end and absf(ex3) <= wh - 4.0 and absf(ey3) <= wh - 4.0:
							t_end = min_end
					var s_l: float = cum_s[land_ns - 1]
					var s_shore: float = s_l + t_shore
					var ext: float = maxf(t_end - t_shore, 1.0)
					var flare: float = 150.0
					var s_a: float = maxf(s_shore - flare, 0.0)
					var width_at := func(s_arc: float) -> float:
						if s_arc <= 0.0:
							return samples[0].hw
						if s_arc >= s_l:
							return samples[land_ns - 1].hw
						var lo_i: int = 0
						var hi_i: int = land_ns - 1
						while hi_i - lo_i > 1:
							var mid_i: int = (lo_i + hi_i) / 2
							if cum_s[mid_i] <= s_arc:
								lo_i = mid_i
							else:
								hi_i = mid_i
						var span2: float = maxf(cum_s[hi_i] - cum_s[lo_i], 1e-4)
						var ff: float = clampf((s_arc - cum_s[lo_i]) / span2, 0.0, 1.0)
						return samples[lo_i].hw + (samples[hi_i].hw - samples[lo_i].hw) * ff
					var hw_up: float = minf(float(width_at.call(s_a)), hw_base)
					var hw_upstream: float = minf(float(width_at.call(maxf(s_shore - 200.0, 0.0))), hw_base)
					var hw_mouth: float = hw_mouth_t
					var hw_shore: float = minf(maxf(hw_base * 1.35, hw_base + 0.8), hw_mouth)
					var width_profile := func(s_arc: float) -> float:
						if s_arc <= s_a:
							return hw_up
						if s_arc <= s_shore:
							var ff: float = N._smoothstep((s_arc - s_a) / maxf(s_shore - s_a, 1.0))
							return hw_up + (hw_shore - hw_up) * ff
						var ff2: float = N._smoothstep((s_arc - s_shore) / maxf(ext, 1.0))
						return hw_shore + (hw_mouth - hw_shore) * ff2
					for i in land_ns:
						if cum_s[i] >= s_a:
							samples[i].hw = float(width_profile.call(cum_s[i]))
					var n_ext: int = maxi(int(ceil(t_end / STEP)), 1)
					var lflat: float = samples[land_ns - 1].flat
					for m in range(1, n_ext + 1):
						var tt3: float = minf(float(m) * STEP, t_end)
						var s_arc: float = s_l + tt3
						var hw3: float = float(width_profile.call(s_arc))
						var vw3: float = minf(hw3 * 1.7 + 7.0, 120.0)
						samples.append(_Vtx.new(lx + sx * tt3, ly + sy * tt3, hw3, vw3, 0.02, lflat, 0.0))
						pts.append(Vector2(lx + sx * tt3, ly + sy * tt3))
					var mpx: float = lx + sx * t_end
					var mpy: float = ly + sy * t_end
					mouth_info = RiverMouth.new()
					mouth_info.x = mpx
					mouth_info.y = mpy
					mouth_info.dir_x = sx
					mouth_info.dir_y = sy
					mouth_info.half_w_shore = hw_shore
					mouth_info.half_w_mouth = hw_mouth
					mouth_info.length = ext
					mouth_info.flux = flux[last_cell]
					mouth_info.sea_dist = _sea(mpx, mpy, coast_blur)
					mouth_info.shore_x = lx + sx * t_shore
					mouth_info.shore_y = ly + sy * t_shore
					mouth_info.land_x = lx
					mouth_info.land_y = ly
					mouth_info.half_w_upstream = hw_upstream
			var ns2: int = samples.size()
			# Store the refined river points.
			var start_i: int = rp_x.size()
			for i in ns2:
				var a4: Vector2 = pts[0] if i == 0 else pts[i - 1]
				var b4: Vector2 = pts[ns2 - 1] if i + 1 == ns2 else pts[i + 1]
				var dx4: float = b4.x - a4.x
				var dy4: float = b4.y - a4.y
				var dl4: float = sqrt(dx4 * dx4 + dy4 * dy4)
				var fx4: float = dx4 / dl4 if dl4 > 1e-4 else 0.0
				var fy4: float = dy4 / dl4 if dl4 > 1e-4 else 1.0
				rp_x.append(pts[i].x)
				rp_y.append(pts[i].y)
				rp_hw.append(samples[i].hw)
				rp_fx.append(fx4)
				rp_fy.append(fy4)
				rp_prev.append(-1)
				rp_next.append(-1)
			for i in ns2:
				var gi: int = start_i + i
				if i > 0:
					rp_prev[gi] = gi - 1
				if i + 1 < ns2:
					rp_next[gi] = gi + 1
			river_seg_count += ns2 - 1
			# Bucket the river points.
			for i in ns2:
				var gi2: int = start_i + i
				var pxx: float = rp_x[gi2]
				var pyy: float = rp_y[gi2]
				var hww: float = rp_hw[gi2]
				var pad: float = maxf(hww * 0.94 + 15.0, hww * 1.5) + 2.0
				var bi0: int = int(floorf((pxx - pad + wh) / R_BUCKET))
				var bi1: int = int(floorf((pxx + pad + wh) / R_BUCKET))
				var bj0: int = int(floorf((pyy - pad + wh) / R_BUCKET))
				var bj1: int = int(floorf((pyy + pad + wh) / R_BUCKET))
				for bj in range(maxi(bj0, 0), mini(bj1, rb_ny - 1) + 1):
					for bi in range(maxi(bi0, 0), mini(bi1, rb_nx - 1) + 1):
						rp_buckets[bj * rb_nx + bi].append(gi2)
			# Valley nodes every other sample (~13 px).
			for i in range(0, ns2, 2):
				var sw2: _Vtx = samples[i]
				var vi2: int = vp_x.size()
				vp_x.append(pts[i].x)
				vp_y.append(pts[i].y)
				vp_vw.append(sw2.vw)
				vp_vs.append(sw2.vs)
				vp_lip.append(sw2.lip)
				var pad2: float = sw2.vw + 1.0
				var bi0b: int = int(floorf((pts[i].x - pad2 + wh) / R_BUCKET))
				var bi1b: int = int(floorf((pts[i].x + pad2 + wh) / R_BUCKET))
				var bj0b: int = int(floorf((pts[i].y - pad2 + wh) / R_BUCKET))
				var bj1b: int = int(floorf((pts[i].y + pad2 + wh) / R_BUCKET))
				for bj in range(maxi(bj0b, 0), mini(bj1b, rb_ny - 1) + 1):
					for bi in range(maxi(bi0b, 0), mini(bi1b, rb_nx - 1) + 1):
						vp_buckets[bj * rb_nx + bi].append(vi2)
			# Sinuosity of long chains.
			var plen: float = 0.0
			var mhw: float = 0.0
			for i in ns2:
				if i > 0 and i < land_ns:
					plen += sqrt((pts[i].x - pts[i - 1].x) * (pts[i].x - pts[i - 1].x) + (pts[i].y - pts[i - 1].y) * (pts[i].y - pts[i - 1].y))
				mhw = maxf(mhw, samples[i].hw)
			if plen > 260.0 and mhw >= 4.5:
				var chord: float = maxf(sqrt((pts[land_ns - 1].x - pts[0].x) * (pts[land_ns - 1].x - pts[0].x) + (pts[land_ns - 1].y - pts[0].y) * (pts[land_ns - 1].y - pts[0].y)), 20.0)
				sin_num += plen
				sin_den += chord
			var src := RiverSource.new()
			src.x = pts[0].x
			src.y = pts[0].y
			src.flux = flux[head]
			src.half_w = samples[0].hw if samples.size() > 0 else _width_of(flux[head], flux_span)
			src.elev = raw_elev[head]
			src.max_half_w = mhw
			src.length = plen
			src.reaches_sea = end_kind == 1
			river_sources.append(src)
			if mouth_info != null:
				river_mouths.append(mouth_info)

		# Coarse public valley grid at macro-cell centres.
		for vip in vp_x.size():
			var vx: float = vp_x[vip]
			var vy: float = vp_y[vip]
			var vwv: float = vp_vw[vip]
			var vsv: float = vp_vs[vip]
			var ci0: int = maxi(int(floorf((vx - vwv + wh) / cell)), 0)
			var ci1: int = mini(int(floorf((vx + vwv + wh) / cell)), n - 1)
			var cj0: int = maxi(int(floorf((vy - vwv + wh) / cell)), 0)
			var cj1: int = mini(int(floorf((vy + vwv + wh) / cell)), n - 1)
			for cj in range(cj0, cj1 + 1):
				var cy: float = -wh + (float(cj) + 0.5) * cell
				for cix in range(ci0, ci1 + 1):
					var cx: float = -wh + (float(cix) + 0.5) * cell
					var dx: float = cx - vx
					var dy: float = cy - vy
					var d2: float = dx * dx + dy * dy
					if d2 >= vwv * vwv:
						continue
					var t: float = 1.0 - sqrt(d2) / vwv
					var v: float = vsv * t * sqrt(t)
					var cell_idx: int = cj * n + cix
					if v > valley[cell_idx]:
						valley[cell_idx] = v
		var river_sinuosity: float = float(sin_num / sin_den) if sin_den > 0.0 else 1.0

		# 7. Water table.
		var river_mask: PackedByteArray = PackedByteArray(); river_mask.resize(total); river_mask.fill(0)
		for i in total:
			if active[i] != 0 and ocean[i] == 0 and lake[i] == 0:
				river_mask[i] = 1
		var river_dist: PackedFloat32Array = chamfer_distance(river_mask, n, cell)
		var water_table: PackedFloat32Array = PackedFloat32Array(); water_table.resize(total); water_table.fill(0.0)
		for idx in total:
			var x: float = -wh + float(idx % n) * cell + 0.5 * cell
			var y: float = -wh + float(idx / n) * cell + 0.5 * cell
			var edge_d: float = minf(wh - absf(x), wh - absf(y))
			if ocean[idx] != 0 or edge_d <= REGION_CORE:
				continue
			var h_s: float = clampf(raw_elev[idx], 0.0, 1.0)
			var flat: float = N._smoothstep((erosion[idx] - 0.46) / 0.28)
			var low: float = 1.0 - N._smoothstep((h_s - 0.18) / 0.22)
			var fill: float = clampf((filled[idx] - raw_elev[idx]) / 0.06, 0.0, 1.0)
			var near_r: float = exp(-river_dist[idx] / 240.0)
			var near_s: float = exp(-coast_dist[idx] / 500.0)
			water_table[idx] = clampf((0.55 * fill + 0.50 * near_r + 0.36 * near_s) * low * (0.30 + 0.70 * flat), 0.0, 1.0)

		# 8. Per-region land-only climate proxies + quantile calibration stats.
		var lat_ang: float = (float(s_lat & 0xFFFF) / 65535.0) * TAU
		var lat_x: float = cos(lat_ang)
		var lat_y: float = sin(lat_ang)
		var temp_pot: PackedFloat32Array = PackedFloat32Array(); temp_pot.resize(total); temp_pot.fill(0.5)
		var land_t: PackedFloat32Array = PackedFloat32Array()
		var land_m: PackedFloat32Array = PackedFloat32Array()
		var land_m_warm: PackedFloat32Array = PackedFloat32Array()
		for idx in total:
			var x: float = -wh + float(idx % n) * cell + 0.5 * cell
			var y: float = -wh + float(idx / n) * cell + 0.5 * cell
			var edge_d: float = minf(wh - absf(x), wh - absf(y))
			if ocean[idx] != 0 or lake[idx] != 0 or edge_d <= REGION_CORE:
				continue
			var ut: float = clampf((x * lat_x + y * lat_y) / wh, -1.35, 1.35)
			var t_pot: float = clampf(0.5 \
				+ 0.52 * ut \
				+ 0.26 * N.perlin2(s_rain, x * 0.000085 + 5.0, y * 0.000072 - 3.0) \
				+ 0.035 * N.perlin2(s_lat2, x * 0.0014 + 1.3, y * 0.0011 + 7.7), 0.005, 0.995)
			temp_pot[idx] = t_pot
			var t_c0: float = -8.0 + 38.0 * t_pot
			var pet: float = 58.93 * maxf(t_c0, 0.0)
			var ai: float = precip_mm[idx] / maxf(pet, 60.0)
			var m_ar: float = ai / (1.0 + ai)
			land_t.append(t_pot)
			land_m.append(clampf(m_ar, 0.0, 1.0))
			if t_c0 > 8.0:
				land_m_warm.append(clampf(m_ar, 0.0, 1.0))
		land_t.sort()
		var land_m_use: PackedFloat32Array = land_m_warm if land_m_warm.size() >= 24 else land_m
		land_m_use.sort()
		var temp_q30: float = quantile_sorted(land_t, 0.30)
		var temp_q70: float = quantile_sorted(land_t, 0.70)
		if temp_q70 - temp_q30 < 0.05:
			temp_q30 = 0.30
			temp_q70 = 0.70
		var moist_q33: float = quantile_sorted(land_m_use, 0.33)
		var moist_q67: float = quantile_sorted(land_m_use, 0.67)
		if moist_q67 - moist_q33 < 0.05:
			moist_q33 = 0.33
			moist_q67 = 0.67

		# 9. Typed lakes.
		var lake_kind: PackedByteArray = PackedByteArray(); lake_kind.resize(total); lake_kind.fill(0)
		var seen_lake: PackedByteArray = PackedByteArray(); seen_lake.resize(total); seen_lake.fill(0)
		for start in total:
			if lake[start] == 0 or seen_lake[start] != 0:
				continue
			var comp: PackedInt32Array = PackedInt32Array()
			var q2: PackedInt32Array = PackedInt32Array([start])
			seen_lake[start] = 1
			while q2.size() > 0:
				var u: int = q2[q2.size() - 1]
				q2.remove_at(q2.size() - 1)
				comp.append(u)
				var ux: int = u % n
				var uy: int = u / n
				for d in [[1, 0], [-1, 0], [0, 1], [0, -1]]:
					var nx: int = ux + int(d[0])
					var ny: int = uy + int(d[1])
					if nx >= 0 and ny >= 0 and nx < n and ny < n:
						var ni: int = ny * n + nx
						if lake[ni] != 0 and seen_lake[ni] == 0:
							seen_lake[ni] = 1
							q2.append(ni)
			var sum_h: float = 0.0
			var sum_sl: float = 0.0
			var sum_pr: float = 0.0
			var sum_t: float = 0.0
			var min_coast: float = INF
			var near_order: int = 0
			for u in comp:
				sum_h += maxf(raw_elev[u], 0.0)
				sum_sl += slope[u]
				sum_pr += precip_mm[u]
				sum_t += temp_pot[u]
				min_coast = minf(min_coast, coast_dist[u])
				var ux2: int = u % n
				var uy2: int = u / n
				for jj in range(-1, 2):
					for ii in range(-1, 2):
						var nx: int = ux2 + ii
						var ny: int = uy2 + jj
						if nx >= 0 and ny >= 0 and nx < n and ny < n:
							var ni: int = ny * n + nx
							if active[ni] != 0:
								near_order = maxi(near_order, river_order[ni])
			var cn_f: float = float(comp.size())
			var hh: float = sum_h / cn_f
			var sl_l: float = sum_sl / cn_f
			var pr_l: float = sum_pr / cn_f
			var tp_l: float = sum_t / cn_f
			var kind: int
			if hh >= 0.42 and comp.size() <= 48:
				kind = 1
			elif hh >= 0.22 and hh < 0.50:
				kind = 2
			elif min_coast < 300.0 and sl_l < 0.40:
				kind = 4
			elif near_order >= 3 and sl_l < 0.35:
				kind = 3
			elif tp_l > 0.52 and pr_l < 1400.0 and sl_l < 0.40:
				kind = 5
			elif near_order >= 2:
				kind = 3
			else:
				kind = 5
			for u in comp:
				lake_kind[u] = kind

		# Normalize flux.
		var max_flux: float = 1.0
		for i in total:
			if flux[i] > max_flux:
				max_flux = flux[i]
		for i in total:
			flux[i] = clampf(flux[i] / max_flux, 0.0, 1.0)

		var w := MacroWorld.new()
		w.elev = filled
		w.erosion = erosion
		w.rain = rain
		w.coast = coast_blur
		w.lake = lake
		w.flux = flux
		w.sediment = sediment_blur
		w.pv = pv
		w.cliffiness = cliffiness
		w.caprock = caprock
		w.strata = strata
		w.coast_dist = coast_dist
		w.slope = slope
		w.precip_mm = precip_mm
		w.water_table = water_table
		w.river_order = river_order
		w.lake_kind = lake_kind
		w.temp_q30 = temp_q30
		w.temp_q70 = temp_q70
		w.moist_q33 = moist_q33
		w.moist_q67 = moist_q67
		w.river_dist = river_dist
		w.valley = valley
		w.rb_nx = rb_nx
		w.rb_ny = rb_ny
		w.rp_x = rp_x
		w.rp_y = rp_y
		w.rp_hw = rp_hw
		w.rp_fx = rp_fx
		w.rp_fy = rp_fy
		w.rp_prev = rp_prev
		w.rp_next = rp_next
		w.rp_buckets = rp_buckets
		w.vp_x = vp_x
		w.vp_y = vp_y
		w.vp_vw = vp_vw
		w.vp_vs = vp_vs
		w.vp_lip = vp_lip
		w.vp_buckets = vp_buckets
		w.river_sources = river_sources
		w.river_mouths = river_mouths
		w.river_seg_count = river_seg_count
		w.river_sinuosity = river_sinuosity
		w.ocean_cells = ocean_cells
		w.lake_cells = lake_cells
		return w
