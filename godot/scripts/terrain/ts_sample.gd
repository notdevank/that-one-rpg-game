class_name TsSample
extends RefCounted
## One sample of the continuous field on the 4 px lattice (port of `field.rs::Sample`
## and the interpolated query results). Field names mirror the Rust struct 1:1.
##
## GDScript notes
## ---------------
## * `d` is a `PackedFloat32Array` of `TIER_COUNT = 8` signed contour distances
##   (positive on the high side, clamped to ±DIST_CLAMP).
## * All scalar fields are plain `float` (f64; Rust uses f32 values/formulas).
## * `TsTerrain.sample_at()` returns a fresh instance; `sample_at_into(x, y, out)` and
##   `TsTerrain.NodeGrid.sample_xy_into(x, y, out)` reuse an existing one (no allocation)
##   for hot loops. Treat samples returned by `NodeGrid.node(i, j)` as read-only (they
##   are the grid's own nodes).

var d: PackedFloat32Array = PackedFloat32Array([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
## Base height (px): plains base + micro relief + gated hills and basin dips.
var base: float = 0.0
## Signed rolling-hill slope along the sun direction (px/px).
var hshade: float = 0.0
## Rolling-hill slope magnitude (px/px).
var hgrad: float = 0.0
## Mountain elevation overlay 0..=1 (rock / snow caps).
var elev: float = 0.0
## Distance (px) to the nearest trail centreline, clamped to TRAIL_MAX_D.
var trail: float = 0.0
## Ramp corridor mask 0..=1.
var ramp: float = 0.0
## Signed distance (px) from the corridor's full-strength core edge.
var ramp_w: float = -1.0e9
## Large ground-tone patch field ~ -1..1.
var cluster: float = 0.0
## Small ground-tone clump field ~ -1..1.
var pat: float = 0.0
## Coastal sea / lake field: > 0 open water, -0.16..=0 beach, < -0.16 inland.
var coast: float = 0.0
## River distance in warped river-noise units (0 centreline, 1 bank, > 1 dry).
var river: float = 0.0
## Unit downhill flow vector from the macro drainage network.
var flow_x: float = 0.0
var flow_y: float = 0.0
## Legacy wetland scalar (always 0).
var pool: float = 0.0
## Soft-slope geology weight 0..=1.
var soft: float = 0.0
## Smooth-cliff geology weight 0..=1.
var smooth: float = 0.0
## Raw tier-coordinate gradient (dQ/dx, dQ/dy) per px.
var qx: float = 0.0
var qy: float = 0.0
## Local river water half-width (px) at the nearest channel.
var half_w: float = 0.0
## Distance (px) from the river centreline (60 = far from any channel).
var rdist: float = 0.0
## Carved river valley strength 0..1.
var valley: float = 0.0
## Stateless ridge/gully height offset (px) on highland benches.
var gully: float = 0.0
## Magnitude of the ridge/gully gradient (px/px).
var gully_grad: float = 0.0
## Hydrological sediment / talus signal 0..=1.
var sediment: float = 0.0
## Cliffiness noise 0..=1 (low = natural gap / pass, no cliff).
var cliffiness: float = 0.0
## River-valley gorge strength 0..=1.
var gorge: float = 0.0
## Knickpoint / waterfall-lip strength 0..=1.
var lip: float = 0.0
## Water-table wetness 0..=1.
var water_table: float = 0.0
## Normalised smooth macro slope 0..=1.
var slope_macro: float = 0.0
## Contour-approach alignment 0..=1 of the nearest trail tangent with the local Q gradient.
var ramp_align: float = 0.0


## Copy every field of `o` into this sample (reuses this instance's `d` array).
func copy_from(o: TsSample) -> void:
	base = o.base
	hshade = o.hshade
	hgrad = o.hgrad
	elev = o.elev
	trail = o.trail
	ramp = o.ramp
	ramp_w = o.ramp_w
	cluster = o.cluster
	pat = o.pat
	coast = o.coast
	river = o.river
	flow_x = o.flow_x
	flow_y = o.flow_y
	pool = o.pool
	soft = o.soft
	smooth = o.smooth
	qx = o.qx
	qy = o.qy
	half_w = o.half_w
	rdist = o.rdist
	valley = o.valley
	gully = o.gully
	gully_grad = o.gully_grad
	sediment = o.sediment
	cliffiness = o.cliffiness
	gorge = o.gorge
	lip = o.lip
	water_table = o.water_table
	slope_macro = o.slope_macro
	ramp_align = o.ramp_align
	for k in 8:
		d[k] = o.d[k]


## Deep copy (new instance, new `d` array).
func duplicate_sample() -> TsSample:
	var o := TsSample.new()
	o.copy_from(self)
	return o
