class_name TsMovement
extends RefCounted
## Continuous traversal: `try_step`, `advance_explorer`, the `HeightField` duck type
## (port of crates/terrain_smooth/src/movement.rs) plus the world-wrapper movement
## composition from godot/rust_core/src/world/movement.rs (`solid_blocked`,
## `move_explorer` with steering fan + colliders, `Collider`/`MoveResult` shapes).
##
## A "height field" is any object answering:
##   `height_at(x, y) -> float`, `gradient_at(x, y) -> Vector2`,
##   `is_cliff_at(x, y) -> bool`, `slope_limit_at(x, y) -> float`,
##   `ramp_mask_at(x, y) -> float` (and optionally `sample_xy(x, y)` for reach grids).
## `TsTerrain` itself is a valid field; so are the synthetic test fields below.
##
## Return shapes (GDScript has no Rust enums):
## * `try_step(field, from: Vector2, to: Vector2)` -> `{"outcome": int, "landing": Vector2}`
##   with `OUTCOME_WALK = 0`, `OUTCOME_DROP = 1`, `OUTCOME_BLOCKED = 2`. `landing` is the
##   drop landing (Vector2.ZERO unless outcome is DROP).
## * `advance_explorer(field, from: Vector2, delta: Vector2)` ->
##   `{"pos": Vector2, "drop": null | {"from": Vector2, "landing": Vector2}}`
##   (crate `MoveOutcome`).
## * `slide_to_rest(field, start)` -> `Vector2` or `null` (no clear landing).
## * `move_explorer(field, from, delta, colliders:Array = [], allow_fall:bool = true,
##   steer_dir = null, steer:bool = false)` -> Dictionary with keys `from`, `pos`,
##   `requested`, `drop`, `blocked`, `blocked_axes`, `collider_blocked` (result of one
##   move; `TsWorld.move_explorer` adds the WorldCore dictionary fields).
## * Colliders are `Vector4(x, y, rx, ry)` world-px footprint ellipses; see
##   `parse_colliders()` for the GDScript-friendly inputs.
## * Feeds-box: movement uses `FEET_HALF_W = 4.5`, `FEET_HALF_H = 2.5` (9×5 box);
##   prop-footprint expansion uses `FEET_HALF_X = 4.5`, `FEET_HALF_Y = 2.6` (Bevy runtime).

const Field := preload("res://scripts/terrain/ts_field.gd")

const SLOPE_MAX := 1.15
const RAMP_SLOPE_MAX := 1.8
const RAMP_SLOPE_MASK := 0.4
const WALK_SLOPE_MAX := 4.5
const FEET_HALF_W := 4.5
const FEET_HALF_H := 2.5
const MAX_SUBSTEP_PX := 2.0
const EXIT_STEP_PX := 1.2
const STEP_UP := 4.0
const STEP_DOWN := 4.5
## Feet-box half extents used to expand prop collider ellipses (Bevy runtime).
const FEET_HALF_X := 4.5
const FEET_HALF_Y := 2.6
## Steering fan angles (radians): ±16° and ±32° (Bevy `STEER_ANGLES`).
const STEER_ANGLES := [0.28, -0.28, 0.56, -0.56]
## Score penalty at the widest steer angle (Bevy `STEER_ANGLE_PENALTY`).
const STEER_ANGLE_PENALTY := 0.20
## Fraction of the requested step a clean direct step must cover to skip fallbacks.
const STEER_DIRECT_ACCEPT := 0.90

const OUTCOME_WALK := 0
const OUTCOME_DROP := 1
const OUTCOME_BLOCKED := 2

## 12 sample offsets covering the 9×5 feet box (corners, edge midpoints, quarter points).
const FEET_OFFSETS := [
	[-4.5, -2.5], [4.5, -2.5], [-4.5, 2.5], [4.5, 2.5],
	[-4.5, 0.0], [4.5, 0.0], [0.0, -2.5], [0.0, 2.5],
	[-2.25, -1.25], [2.25, -1.25], [-2.25, 1.25], [2.25, 1.25],
]
const CORNERS := [[-4.5, -2.5], [4.5, -2.5], [-4.5, 2.5], [4.5, 2.5]]


# ======================================================================================
# Synthetic test fields (Rust `FlatField`, `CliffField`, `SideWallField`, `RampField`,
# `HillField`) — inherit the default HeightField rules: gradient by central differences,
# slope-based walls, ramp-aware slope limit.
# ======================================================================================

class HeightFieldDefault:
	extends RefCounted

	func height_at(_x: float, _y: float) -> float:
		return 0.0

	func gradient_at(x: float, y: float) -> Vector2:
		var e: float = 0.25
		var gx: float = (height_at(x + e, y) - height_at(x - e, y)) / (2.0 * e)
		var gy: float = (height_at(x, y + e) - height_at(x, y - e)) / (2.0 * e)
		return Vector2(gx, gy)

	func slope_at(x: float, y: float) -> float:
		var g: Vector2 = gradient_at(x, y)
		return sqrt(g.x * g.x + g.y * g.y)

	func ramp_mask_at(_x: float, _y: float) -> float:
		return 0.0

	func slope_limit_at(x: float, y: float) -> float:
		if ramp_mask_at(x, y) >= RAMP_SLOPE_MASK:
			return RAMP_SLOPE_MAX
		return SLOPE_MAX

	func is_cliff_at(x: float, y: float) -> bool:
		var s: float = slope_at(x, y)
		return s > SLOPE_MAX and s > slope_limit_at(x, y)


## `z = 0` everywhere.
class FlatField:
	extends HeightFieldDefault

	func height_at(_x: float, _y: float) -> float:
		return 0.0


## South-facing cliff at `y = y_cliff`: high ground north of it (z = height), low south.
class CliffField:
	extends HeightFieldDefault
	var y_cliff: float = 0.0
	var height: float = 12.0
	var width: float = 8.0

	func _init(p_y_cliff: float = 0.0, p_height: float = 12.0, p_width: float = 8.0) -> void:
		y_cliff = p_y_cliff
		height = p_height
		width = p_width

	func height_at(x: float, y: float) -> float:
		var bend: float = 0.6 * sin(x * 0.07)
		var t: float = clampf((y - y_cliff - bend) / width + 0.5, 0.0, 1.0)
		var s: float = t * t * (3.0 - 2.0 * t)
		return height * (1.0 - s)


## West-facing wall: walkable for x < x_wall, rising steeply at x = x_wall, with a gentle
## cross slope `-0.25 y`.
class SideWallField:
	extends HeightFieldDefault
	var x_wall: float = 0.0
	var height: float = 20.0
	var width: float = 6.0

	func _init(p_x_wall: float = 0.0, p_height: float = 20.0, p_width: float = 6.0) -> void:
		x_wall = p_x_wall
		height = p_height
		width = p_width

	func height_at(x: float, y: float) -> float:
		var t: float = clampf((x - x_wall) / width + 0.5, 0.0, 1.0)
		var s: float = t * t * (3.0 - 2.0 * t)
		return s * height - 0.25 * y


## Walkable ramp: `z = slope * (plateau_y - y)` rising north, capped at `top`.
class RampField:
	extends HeightFieldDefault
	var slope: float = 0.5
	var plateau_y: float = 0.0
	var top: float = 30.0

	func _init(p_slope: float = 0.5, p_plateau_y: float = 0.0, p_top: float = 30.0) -> void:
		slope = p_slope
		plateau_y = p_plateau_y
		top = p_top

	func height_at(_x: float, y: float) -> float:
		var rise: float = maxf(plateau_y - y, 0.0) * slope
		return minf(rise, top)


## Rolling-hill field: smooth undulation with bounded gradient.
class HillField:
	extends HeightFieldDefault
	var amp: float = 6.0
	var k: float = 0.05

	func _init(p_amp: float = 6.0, p_k: float = 0.05) -> void:
		amp = p_amp
		k = p_k

	func height_at(x: float, y: float) -> float:
		return amp * sin(x * k) * cos(y * k * 0.8)


## Height-field view backed by a precomputed `TsTerrain.NodeGrid` (fast sampling; Rust
## `GridField`). Analytic slope from the lattice sample.
class GridField:
	extends RefCounted
	var nodes = null

	func _init(nodes_) -> void:
		nodes = nodes_

	func height_at(x: float, y: float) -> float:
		return nodes.height_at(x, y)

	func sample_xy(x: float, y: float) -> TsSample:
		return nodes.sample_xy(x, y)

	func slope_at(x: float, y: float) -> float:
		return Field.slope_mag_of(nodes.sample_xy(x, y))

	func ramp_mask_at(x: float, y: float) -> float:
		return Field.ramp_mask_from_trail(nodes.sample_xy(x, y).trail)

	func slope_limit_at(_x: float, _y: float) -> float:
		return WALK_SLOPE_MAX

	func is_cliff_at(x: float, y: float) -> bool:
		var s: TsSample = nodes.sample_xy(x, y)
		return Field.is_cliff_sample(s) or Field.slope_mag_of(s) > WALK_SLOPE_MAX


# ======================================================================================
# Internal rules
# ======================================================================================

static func _downhill_dir(field, p: Vector2) -> Vector3:
	var g: Vector2 = field.gradient_at(p.x, p.y)
	var gm: float = sqrt(g.x * g.x + g.y * g.y)
	if not is_finite(gm) or gm <= 1e-4:
		return Vector3(0.0, 0.0, 0.0)
	return Vector3(-g.x / gm, -g.y / gm, gm)


## True when the segment a -> b crosses a wall sample at fractions 0.25/0.5/0.75/1.
static func _segment_steep(field, a: Vector2, b: Vector2) -> bool:
	for f in [0.25, 0.5, 0.75, 1.0]:
		if field.is_cliff_at(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f):
			return true
	return false


## True when the 9×5 feet box centred on `p` clears all walls.
static func _landing_clear(field, p: Vector2) -> bool:
	if field.is_cliff_at(p.x, p.y):
		return false
	for off in FEET_OFFSETS:
		if field.is_cliff_at(p.x + float(off[0]), p.y + float(off[1])):
			return false
	return true


## Axis-separated walking move without drops (centre + feet-box corners). Returns the
## new Vector2 or null when neither axis moved.
static func _walk_local(field, from: Vector2, delta: Vector2):
	var pos: Vector2 = from
	var walked: bool = false
	for ax in [[delta.x, 0.0], [0.0, delta.y]]:
		var axx: float = ax[0]
		var ayy: float = ax[1]
		var total: float = axx if axx != 0.0 else ayy
		if total == 0.0:
			continue
		var steps: int = maxi(int(ceil(absf(total) / MAX_SUBSTEP_PX)), 1)
		var step: float = total / float(steps)
		for _si in steps:
			var candidate := Vector2(pos.x + (step if axx != 0.0 else 0.0), pos.y + (step if ayy != 0.0 else 0.0))
			if _try_step_local(field, pos, candidate) != OUTCOME_WALK:
				break
			if not _corners_clean(field, pos, candidate):
				break
			pos = candidate
			walked = true
	if walked:
		return pos
	return null


## True when a landing has at least one legal exit step of ~1.2 px in some 8-way dir.
static func _landing_has_exit(field, p: Vector2) -> bool:
	if not _landing_clear(field, p):
		return false
	for i in 8:
		var a: float = float(i) * TAU / 8.0
		var delta := Vector2(cos(a) * EXIT_STEP_PX, sin(a) * EXIT_STEP_PX)
		var q = _walk_local(field, p, delta)
		if q != null:
			var dx: float = q.x - p.x
			var dy: float = q.y - p.y
			if sqrt(dx * dx + dy * dy) > EXIT_STEP_PX * 0.5:
				return true
	return false


## Clear feet box and at least one legal exit step.
static func _landing_ready(field, p: Vector2) -> bool:
	return _landing_clear(field, p) and _landing_has_exit(field, p)


static func _descend(field, p: Vector2, max_steps: int) -> Vector2:
	for _i in max_steps:
		var d: Vector3 = _downhill_dir(field, p)
		if d.z <= 1.0:
			break
		p.x += d.x * 0.7
		p.y += d.y * 0.7
	return p


## Slide downhill from `start` until the ground is gentle and the feet box is clear.
## Returns the landing Vector2 or null (narrow pit / no escapable landing).
static func slide_to_rest(field, start: Vector2):
	var p: Vector2 = start
	p = _descend(field, p, 2400)
	for _it in 128:
		if _landing_ready(field, p):
			return p
		var vx: float = 0.0
		var vy: float = 0.0
		for off in FEET_OFFSETS:
			var ox: float = float(off[0])
			var oy: float = float(off[1])
			var c := Vector2(p.x + ox, p.y + oy)
			if not _segment_steep(field, p, c):
				continue
			var best: Vector3 = Vector3(0.0, 0.0, 0.0)
			for f in [0.25, 0.5, 0.75, 1.0]:
				var m := Vector2(p.x + ox * f, p.y + oy * f)
				var g: Vector3 = _downhill_dir(field, m)
				if g.z > best.z:
					best = g
			if best.z > 0.0:
				vx += best.x
				vy += best.y
			else:
				var l: float = maxf(sqrt(ox * ox + oy * oy), 1e-3)
				vx -= ox / l
				vy -= oy / l
		var ln: float = sqrt(vx * vx + vy * vy)
		if ln < 1e-4:
			var dh: Vector3 = _downhill_dir(field, p)
			if dh.z > 0.0:
				vx = dh.x
				vy = dh.y
			else:
				break
		else:
			vx /= ln
			vy /= ln
		p.x += vx * 0.6
		p.y += vy * 0.6
		p = _descend(field, p, 128)
	if _landing_ready(field, p):
		return p
	# Final safety net: scan outward for the nearest clear landing at/below the height.
	var z_here: float = field.height_at(p.x, p.y)
	for ring in range(1, 41):
		var r: float = float(ring) * 0.75
		var n: int = maxi(ring * 6, 8)
		var has_best: bool = false
		var best_z: float = 0.0
		var best_p: Vector2 = Vector2.ZERO
		for i in n:
			var a: float = float(i) * TAU / float(n)
			var q := Vector2(p.x + cos(a) * r, p.y + sin(a) * r)
			if _landing_ready(field, q) and field.height_at(q.x, q.y) <= z_here + STEP_UP:
				if has_best:
					var z: float = field.height_at(q.x, q.y)
					if z < best_z:
						best_z = z
						best_p = q
				else:
					best_z = field.height_at(q.x, q.y)
					best_p = q
					has_best = true
		if has_best:
			return best_p
	return null


## Non-drop step classification (0 Walk, 1 Drop, 2 Blocked).
static func _try_step_local(field, from: Vector2, to: Vector2) -> int:
	var z0: float = field.height_at(from.x, from.y)
	var z1: float = field.height_at(to.x, to.y)
	var dx: float = to.x - from.x
	var dy: float = to.y - from.y
	var length: float = sqrt(dx * dx + dy * dy)
	var walk_to: float = field.slope_limit_at(to.x, to.y)
	if z1 > z0 + STEP_UP + walk_to * length:
		return OUTCOME_BLOCKED
	if field.is_cliff_at(to.x, to.y):
		if z1 < z0 - 0.05:
			return OUTCOME_DROP
		return OUTCOME_BLOCKED
	if length > 0.55:
		var n: int = int(ceil(length / 0.5))
		var prev: float = z0
		var falling: bool = z1 < z0 - 0.75
		var steep_inner: bool = false
		for i in range(1, n):
			var t: float = float(i) / float(n)
			var px: float = from.x + dx * t
			var py: float = from.y + dy * t
			var zi: float = field.height_at(px, py)
			var walk_i: float = field.slope_limit_at(px, py)
			if zi > z0 + STEP_UP + walk_i * length * t:
				return OUTCOME_BLOCKED
			if zi > prev + 0.02:
				falling = false
			prev = zi
			if field.is_cliff_at(px, py):
				steep_inner = true
		if steep_inner:
			if falling:
				return OUTCOME_DROP
			return OUTCOME_BLOCKED
	if z1 < z0 - (STEP_DOWN + walk_to * length):
		return OUTCOME_DROP
	return OUTCOME_WALK


## Decide one movement query `from -> to`: `{"outcome": 0|1|2, "landing": Vector2}`.
static func try_step(field, from: Vector2, to: Vector2) -> Dictionary:
	var kind: int = _try_step_local(field, from, to)
	if kind == OUTCOME_WALK:
		return {"outcome": OUTCOME_WALK, "landing": Vector2.ZERO}
	if kind == OUTCOME_DROP:
		var landing = slide_to_rest(field, to)
		if landing != null:
			return {"outcome": OUTCOME_DROP, "landing": landing}
		return {"outcome": OUTCOME_BLOCKED, "landing": Vector2.ZERO}
	return {"outcome": OUTCOME_BLOCKED, "landing": Vector2.ZERO}


## A corner vetoes only when the feet box would climb into higher steep ground and the
## corner step itself is Blocked.
static func _corner_wall(field, centre: Vector2, corner: Vector2) -> bool:
	if field.height_at(corner.x, corner.y) <= field.height_at(centre.x, centre.y) + 0.05:
		return false
	if not _segment_steep(field, centre, corner):
		return false
	return _try_step_local(field, centre, corner) == OUTCOME_BLOCKED


## Four feet-box corners: a corner vetoes only when newly blocked (not already blocked at
## the old centre).
static func _corners_clean(field, from: Vector2, candidate: Vector2) -> bool:
	for off in CORNERS:
		var ox: float = float(off[0])
		var oy: float = float(off[1])
		var corner := Vector2(candidate.x + ox, candidate.y + oy)
		if not _corner_wall(field, candidate, corner):
			continue
		var old_corner := Vector2(from.x + ox, from.y + oy)
		if _try_step_local(field, from, old_corner) != OUTCOME_BLOCKED:
			return false
	return true


## Move the explorer feet point by `delta`: axis-separated <= 2 px substeps, 9×5 feet box,
## structural cliffs, drops resolved to a landing at the cliff base. Returns
## `{"pos": Vector2, "drop": null | {"from": Vector2, "landing": Vector2}}`.
static func advance_explorer(field, from: Vector2, delta: Vector2) -> Dictionary:
	var pos: Vector2 = from
	var drop = null
	for ax in [[delta.x, 0.0], [0.0, delta.y]]:
		var axx: float = ax[0]
		var ayy: float = ax[1]
		var total: float = axx if axx != 0.0 else ayy
		if total == 0.0:
			continue
		var steps: int = maxi(int(ceil(absf(total) / MAX_SUBSTEP_PX)), 1)
		var step: float = total / float(steps)
		for _si in steps:
			var candidate := Vector2(pos.x + (step if axx != 0.0 else 0.0), pos.y + (step if ayy != 0.0 else 0.0))
			var out: Dictionary = try_step(field, pos, candidate)
			var kind: int = out["outcome"]
			if kind == OUTCOME_BLOCKED:
				break
			if kind == OUTCOME_DROP:
				var landing: Vector2 = out["landing"]
				drop = {"from": pos, "landing": landing}
				pos = landing
				break
			if _corners_clean(field, pos, candidate):
				pos = candidate
			else:
				break
		if drop != null:
			break
	return {"pos": pos, "drop": drop}


# ======================================================================================
# Prop-footprint colliders + world-wrapper composition (rust_core/src/world/movement.rs)
# ======================================================================================

## Parse GDScript-friendly collider inputs into `Array` of `Vector4(x, y, rx, ry)`:
## entries may be `[x, y, rx, ry]` arrays, `PackedFloat32Array` / `PackedFloat64Array`
## (>= 4 numbers), `{"x","y","rx","ry"}` dictionaries, `Vector4`s, or a top-level
## `PackedVector4Array`. Invalid entries are ignored.
static func parse_colliders(v) -> Array:
	var out: Array = []
	if v == null:
		return out
	if v is PackedVector4Array:
		for k in v.size():
			out.append(v[k])
		return out
	if v is Array:
		for e in v:
			if e is Dictionary:
				var d: Dictionary = e
				if d.has("x") and d.has("y") and d.has("rx") and d.has("ry"):
					out.append(Vector4(float(d["x"]), float(d["y"]), float(d["rx"]), float(d["ry"])))
			elif e is Vector4:
				out.append(e)
			elif e is PackedVector4Array:
				for k in e.size():
					out.append(e[k])
			elif e is Array or e is PackedFloat32Array or e is PackedFloat64Array or e is PackedInt32Array:
				if e.size() >= 4:
					out.append(Vector4(float(e[0]), float(e[1]), float(e[2]), float(e[3])))
		return out
	if v is Dictionary:
		var d2: Dictionary = v
		if d2.has("x") and d2.has("y") and d2.has("rx") and d2.has("ry"):
			out.append(Vector4(float(d2["x"]), float(d2["y"]), float(d2["rx"]), float(d2["ry"])))
	return out


## True when moving from `from` to `to` would enter (or press deeper into) a solid prop
## footprint: the footprint ellipse expanded by the 4.5 × 2.6 px feet half extents.
## Moving out from inside/on an ellipse is always allowed.
static func solid_blocked(colliders: Array, from: Vector2, to: Vector2) -> bool:
	for c in colliders:
		var cv: Vector4 = c
		if not (cv.z > 0.0 and cv.w > 0.0):
			continue
		var rx: float = cv.z + FEET_HALF_X
		var ry: float = cv.w + FEET_HALF_Y
		var nx: float = (to.x - cv.x) / rx
		var ny: float = (to.y - cv.y) / ry
		var n2: float = nx * nx + ny * ny
		if n2 >= 1.0:
			continue
		var ox: float = (from.x - cv.x) / rx
		var oy: float = (from.y - cv.y) / ry
		var o2: float = ox * ox + oy * oy
		if o2 >= 1.0 or n2 < o2 - 1e-6:
			return true
	return false


static func _steer_candidates(delta: Vector2) -> Array:
	var length: float = sqrt(delta.x * delta.x + delta.y * delta.y)
	if not is_finite(length) or length <= 1.0e-6:
		return []
	var out: Array = []
	out.append([delta, 0.0])
	var max_angle: float = 1.0e-3
	for a in STEER_ANGLES:
		max_angle = maxf(max_angle, absf(a))
	for angle in STEER_ANGLES:
		var s: float = sin(angle)
		var c: float = cos(angle)
		var step := Vector2(delta.x * c - delta.y * s, delta.x * s + delta.y * c)
		out.append([step, STEER_ANGLE_PENALTY * absf(angle) / max_angle])
	if absf(delta.x) > 1.0e-6 and absf(delta.y) > 1.0e-6:
		for step2 in [Vector2(delta.x, 0.0), Vector2(0.0, delta.y)]:
			var sl: float = sqrt(step2.x * step2.x + step2.y * step2.y)
			var cosang: float = clampf((step2.x * delta.x + step2.y * delta.y) / (sl * length), -1.0, 1.0)
			var angle2: float = acos(cosang)
			out.append([step2, STEER_ANGLE_PENALTY * minf(angle2 / max_angle, 1.6)])
	return out


static func _result(from: Vector2, pos: Vector2, requested: Vector2, drop, blocked: bool, blocked_axes: int, collider_blocked: bool, steered: bool) -> Dictionary:
	return {
		"from": from, "pos": pos, "requested": requested, "drop": drop,
		"blocked": blocked, "blocked_axes": blocked_axes,
		"collider_blocked": collider_blocked, "steered": steered,
	}


## Complete a result from the accepted crate outcome (Rust `finish`).
static func _finish(from: Vector2, delta: Vector2, outcome: Dictionary, steered: bool, collider_blocked: bool) -> Dictionary:
	var drop = outcome["drop"]
	var blocked_axes: int = 0
	if drop == null:
		var pos: Vector2 = outcome["pos"]
		if absf(delta.x) > 1.0e-6 and absf((pos.x - from.x) - delta.x) > 0.05:
			blocked_axes |= 1
		if absf(delta.y) > 1.0e-6 and absf((pos.y - from.y) - delta.y) > 0.05:
			blocked_axes |= 2
	return _result(from, outcome["pos"], delta, drop, blocked_axes != 0, blocked_axes, collider_blocked, steered)


## Score a non-drop walk candidate; returns [best, collider_blocked].
static func _consider(outcome: Dictionary, penalty: float, colliders: Array, from: Vector2, ref_dir: Vector2, length: float, best, collider_blocked: bool) -> Array:
	if outcome["drop"] != null:
		return [best, collider_blocked]
	var pos: Vector2 = outcome["pos"]
	if solid_blocked(colliders, from, pos):
		return [best, true]
	var movedx: float = pos.x - from.x
	var movedy: float = pos.y - from.y
	var score: float = (movedx * ref_dir.x + movedy * ref_dir.y) / length - penalty
	if best == null:
		return [[score, outcome], collider_blocked]
	if score > float(best[0]) + 1.0e-4:
		return [[score, outcome], collider_blocked]
	return [best, collider_blocked]


## Move the explorer feet point by `delta` with the world-wrapper composition (terrain
## walker + prop-footprint colliders + optional steering fan).
## Returns `{from, pos, requested, drop, blocked, blocked_axes, collider_blocked, steered}`
## (Rust `MoveResult`); `drop` is null or `{from: Vector2, landing: Vector2}`.
static func move_explorer(field, from: Vector2, delta: Vector2, colliders: Array = [], allow_fall: bool = true, steer_dir = null, steer: bool = false) -> Dictionary:
	var length: float = sqrt(delta.x * delta.x + delta.y * delta.y)
	if not is_finite(length) or length <= 1.0e-6 or not is_finite(from.x) or not is_finite(from.y):
		return _result(from, from, delta, null, false, 0, false, false)
	if not steer:
		var direct: Dictionary = advance_explorer(field, from, delta)
		var ddrop = direct["drop"]
		var dest: Vector2 = direct["pos"] if ddrop == null else ddrop["landing"]
		if solid_blocked(colliders, from, dest):
			var ba: int = (1 if absf(delta.x) > 1.0e-6 else 0) | (2 if absf(delta.y) > 1.0e-6 else 0)
			return _result(from, from, delta, null, true, ba, true, false)
		if ddrop != null and not allow_fall:
			return _result(from, from, delta, null, false, 0, false, false)
		return _finish(from, delta, direct, false, false)
	# ---- steering composition ----
	var ref_dir: Vector2 = Vector2(delta.x / length, delta.y / length)
	if steer_dir != null:
		var sd: Vector2 = steer_dir
		if is_finite(sd.x) and is_finite(sd.y) and sd.x * sd.x + sd.y * sd.y > 1.0e-8:
			var l: float = sqrt(sd.x * sd.x + sd.y * sd.y)
			ref_dir = Vector2(sd.x / l, sd.y / l)
	var best = null
	var collider_blocked: bool = false
	# 1. Direct momentum step, x-then-y: a clear drop is authoritative.
	var direct2: Dictionary = advance_explorer(field, from, delta)
	var ddrop2 = direct2["drop"]
	var direct_dest: Vector2 = direct2["pos"] if ddrop2 == null else ddrop2["landing"]
	var direct_clash: bool = solid_blocked(colliders, from, direct_dest)
	if direct_clash:
		collider_blocked = true
	if ddrop2 != null:
		if allow_fall and not direct_clash:
			return _finish(from, delta, direct2, false, false)
	elif not direct_clash:
		var dpos: Vector2 = direct2["pos"]
		var mdx: float = dpos.x - from.x
		var mdy: float = dpos.y - from.y
		var moved: float = sqrt(mdx * mdx + mdy * mdy)
		if moved >= length * STEER_DIRECT_ACCEPT:
			return _finish(from, delta, direct2, false, false)
		var score: float = (mdx * ref_dir.x + mdy * ref_dir.y) / length
		best = [score, direct2]
	# 2. Alternate y-then-x order for diagonal steps (drops never allowed here).
	if absf(delta.x) > 1.0e-6 and absf(delta.y) > 1.0e-6:
		var first: Dictionary = advance_explorer(field, from, Vector2(0.0, delta.y))
		if first["drop"] == null:
			var second: Dictionary = advance_explorer(field, first["pos"], Vector2(delta.x, 0.0))
			var cr: Array = _consider(second, 0.0, colliders, from, ref_dir, length, best, collider_blocked)
			best = cr[0]
			collider_blocked = cr[1]
	# 3. Steering fan around the intended direction at the same step length; every
	#    candidate is tried in both axis orders (drops are never selected here).
	for cand in _steer_candidates(Vector2(ref_dir.x * length, ref_dir.y * length)):
		var cstep: Vector2 = cand[0]
		var cpen: float = cand[1]
		if cstep.x * cstep.x + cstep.y * cstep.y <= 1.0e-12:
			continue
		var cfirst: Dictionary = advance_explorer(field, from, cstep)
		var cr2: Array = _consider(cfirst, cpen, colliders, from, ref_dir, length, best, collider_blocked)
		best = cr2[0]
		collider_blocked = cr2[1]
		if absf(cstep.x) > 1.0e-6 and absf(cstep.y) > 1.0e-6:
			var y_first: Dictionary = advance_explorer(field, from, Vector2(0.0, cstep.y))
			if y_first["drop"] == null:
				var csecond: Dictionary = advance_explorer(field, y_first["pos"], Vector2(cstep.x, 0.0))
				var cr3: Array = _consider(csecond, cpen, colliders, from, ref_dir, length, best, collider_blocked)
				best = cr3[0]
				collider_blocked = cr3[1]
	if best != null:
		return _finish(from, delta, best[1], true, collider_blocked)
	return _finish(from, delta, {"pos": from, "drop": null}, false, collider_blocked)
