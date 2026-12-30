class_name TsGrassData
extends RefCounted
## G1 ground-grass stamp pixel maps — GENERATED from
## crates/terrain_smooth/src/grass_paint_data.rs (via tools/grass_gen/build_library.py).
## Port of grass_paint_data.rs: same stamps, cell sizes, anchor jitter ranges and seeds.
## Each stamp pixel table is a PackedByteArray of w*h entries (row-major from the stamp's
## top-left corner); 255 = no pixel, 0..=11 = palette code resolved by TsGrass.grass_code_color.

const LAYER_COUNT := 6
const NONE := 255

## Layer order: 0 LEAVES, 1 TICKS, 2 SMALL, 3 MEDIUM, 4 HERO, 5 FLOWERS.
static var CELL: PackedInt32Array = PackedInt32Array([24, 8, 14, 30, 56, 48])
static var AX0: PackedInt32Array = PackedInt32Array([4, 2, 3, 8, 12, 10])
static var AX_SPAN: PackedInt32Array = PackedInt32Array([16, 4, 8, 15, 32, 28])
static var AY0: PackedInt32Array = PackedInt32Array([10, 3, 5, 10, 18, 14])
static var AY_SPAN: PackedInt32Array = PackedInt32Array([11, 4, 8, 14, 28, 26])

static var SEED: Array[int] = [0x4752415353310004, 0x4752415353310005, 0x4752415353310001, 0x4752415353310002, 0x4752415353310006, 0x4752415353310003]

## Per layer: stamp pixel tables (Array of PackedByteArray, one per stamp).
static var TABLES: Array = []
## Per layer: stamp widths / heights (PackedInt32Array, one entry per stamp).
static var WS: Array = []
static var HS: Array = []

static var _initialised := false

static func _static_init() -> void:
	_init_tables()

static func _init_tables() -> void:
	if _initialised:
		return
	_initialised = true
	var t_LEAVES_tables: Array = []
	var t_LEAVES_ws: PackedInt32Array = PackedInt32Array()
	var t_LEAVES_hs: PackedInt32Array = PackedInt32Array()
	t_LEAVES_tables.append(PackedByteArray([255, 8, 8, 255, 255, 8, 6, 8, 8, 255, 255, 2, 8, 255, 255]))
	t_LEAVES_ws.append(5)
	t_LEAVES_hs.append(3)
	t_LEAVES_tables.append(PackedByteArray([255, 9, 9, 255, 255, 9, 6, 9, 9, 255, 255, 2, 9, 255, 255]))
	t_LEAVES_ws.append(5)
	t_LEAVES_hs.append(3)
	t_LEAVES_tables.append(PackedByteArray([255, 8, 8, 255, 8, 6, 8, 8, 255, 2, 8, 255]))
	t_LEAVES_ws.append(4)
	t_LEAVES_hs.append(3)
	t_LEAVES_tables.append(PackedByteArray([8, 255, 8, 255, 255, 255, 8, 6, 8, 9, 9, 255, 255, 2, 8, 255, 9, 255]))
	t_LEAVES_ws.append(6)
	t_LEAVES_hs.append(3)
	TABLES.append(t_LEAVES_tables)
	WS.append(t_LEAVES_ws)
	HS.append(t_LEAVES_hs)
	var t_TICKS_tables: Array = []
	var t_TICKS_ws: PackedInt32Array = PackedInt32Array()
	var t_TICKS_hs: PackedInt32Array = PackedInt32Array()
	t_TICKS_tables.append(PackedByteArray([255, 5, 255, 255, 4, 255, 255, 2, 255]))
	t_TICKS_ws.append(3)
	t_TICKS_hs.append(3)
	t_TICKS_tables.append(PackedByteArray([255, 4, 5, 255, 255, 255, 4, 255, 255, 255, 2, 255]))
	t_TICKS_ws.append(4)
	t_TICKS_hs.append(3)
	t_TICKS_tables.append(PackedByteArray([4, 255, 255, 5, 255, 4, 255, 4, 255, 255, 2, 255]))
	t_TICKS_ws.append(4)
	t_TICKS_hs.append(3)
	t_TICKS_tables.append(PackedByteArray([255, 255, 5, 255, 255, 255, 4, 255, 4, 255, 255, 255, 2, 255, 255]))
	t_TICKS_ws.append(5)
	t_TICKS_hs.append(3)
	t_TICKS_tables.append(PackedByteArray([255, 4, 255, 5, 255, 2, 2, 255]))
	t_TICKS_ws.append(4)
	t_TICKS_hs.append(2)
	t_TICKS_tables.append(PackedByteArray([4, 5, 255, 255, 2, 255]))
	t_TICKS_ws.append(3)
	t_TICKS_hs.append(2)
	TABLES.append(t_TICKS_tables)
	WS.append(t_TICKS_ws)
	HS.append(t_TICKS_hs)
	var t_SMALL_tables: Array = []
	var t_SMALL_ws: PackedInt32Array = PackedInt32Array()
	var t_SMALL_hs: PackedInt32Array = PackedInt32Array()
	t_SMALL_tables.append(PackedByteArray([255, 5, 255, 255, 5, 255, 255, 4, 255, 255, 4, 255, 255, 4, 5, 255, 4, 255, 255, 2, 3, 3, 2, 255, 255, 255, 1, 1, 255, 255]))
	t_SMALL_ws.append(6)
	t_SMALL_hs.append(5)
	t_SMALL_tables.append(PackedByteArray([255, 4, 255, 255, 255, 5, 255, 4, 255, 255, 5, 4, 255, 2, 4, 255, 4, 255, 255, 255, 1, 1, 2, 255]))
	t_SMALL_ws.append(6)
	t_SMALL_hs.append(4)
	t_SMALL_tables.append(PackedByteArray([255, 5, 255, 255, 5, 255, 255, 255, 4, 255, 4, 255, 255, 4, 2, 4, 255, 3, 255, 255, 1, 1, 255, 255]))
	t_SMALL_ws.append(6)
	t_SMALL_hs.append(4)
	t_SMALL_tables.append(PackedByteArray([255, 5, 255, 255, 255, 5, 255, 4, 255, 5, 255, 4, 255, 4, 4, 4, 255, 4, 255, 255, 2, 3, 2, 255, 255, 255, 255, 1, 255, 255]))
	t_SMALL_ws.append(6)
	t_SMALL_hs.append(5)
	t_SMALL_tables.append(PackedByteArray([255, 255, 5, 255, 255, 255, 5, 4, 5, 255, 255, 2, 3, 2, 255, 255, 255, 1, 255, 255]))
	t_SMALL_ws.append(5)
	t_SMALL_hs.append(4)
	t_SMALL_tables.append(PackedByteArray([255, 4, 255, 5, 255, 255, 4, 5, 4, 255, 255, 255, 3, 2, 255, 255, 255, 1, 255, 255]))
	t_SMALL_ws.append(5)
	t_SMALL_hs.append(4)
	t_SMALL_tables.append(PackedByteArray([255, 255, 5, 255, 255, 255, 5, 255, 255, 4, 255, 255, 5, 4, 255, 5, 255, 4, 255, 4, 255, 255, 4, 255, 4, 4, 255, 3, 255, 255, 2, 3, 3, 2, 255]))
	t_SMALL_ws.append(7)
	t_SMALL_hs.append(5)
	t_SMALL_tables.append(PackedByteArray([255, 5, 255, 5, 255, 4, 255, 4, 255, 4, 255, 4, 3, 4, 255, 255, 255, 1, 255, 255]))
	t_SMALL_ws.append(5)
	t_SMALL_hs.append(4)
	TABLES.append(t_SMALL_tables)
	WS.append(t_SMALL_ws)
	HS.append(t_SMALL_hs)
	var t_MEDIUM_tables: Array = []
	var t_MEDIUM_ws: PackedInt32Array = PackedInt32Array()
	var t_MEDIUM_hs: PackedInt32Array = PackedInt32Array()
	t_MEDIUM_tables.append(PackedByteArray([255, 255, 255, 5, 255, 255, 255, 255, 5, 255, 255, 255, 255, 255, 4, 255, 255, 255, 255, 4, 255, 255, 255, 5, 255, 4, 255, 255, 5, 255, 4, 255, 5, 255, 4, 255, 4, 4, 255, 4, 255, 4, 255, 4, 255, 4, 255, 2, 3, 255, 3, 255, 3, 3, 255, 255, 255, 2, 3, 3, 3, 3, 3, 2, 255, 255, 255, 255, 255, 1, 2, 2, 1, 1, 255, 255, 255]))
	t_MEDIUM_ws.append(11)
	t_MEDIUM_hs.append(7)
	t_MEDIUM_tables.append(PackedByteArray([255, 255, 255, 255, 5, 255, 255, 255, 5, 255, 255, 255, 255, 255, 255, 255, 4, 255, 255, 255, 4, 255, 255, 255, 255, 5, 255, 255, 4, 255, 255, 5, 4, 255, 255, 5, 255, 4, 255, 5, 4, 255, 255, 4, 4, 255, 5, 255, 255, 4, 4, 255, 4, 4, 255, 5, 4, 255, 4, 255, 255, 2, 3, 255, 2, 3, 255, 3, 3, 255, 3, 255, 255, 255, 2, 3, 3, 3, 3, 3, 3, 2, 255, 255, 255, 255, 255, 1, 2, 255, 1, 1, 255, 255, 255, 255]))
	t_MEDIUM_ws.append(12)
	t_MEDIUM_hs.append(8)
	t_MEDIUM_tables.append(PackedByteArray([255, 255, 5, 255, 255, 255, 5, 255, 255, 255, 5, 255, 255, 255, 5, 255, 4, 255, 5, 255, 4, 255, 5, 255, 4, 255, 255, 4, 255, 4, 4, 4, 255, 4, 4, 4, 255, 4, 255, 255, 2, 3, 255, 3, 3, 2, 3, 3, 255, 3, 2, 255, 255, 255, 2, 3, 3, 3, 3, 3, 3, 3, 2, 255, 255, 255, 255, 255, 1, 2, 1, 2, 1, 2, 1, 255, 255, 255]))
	t_MEDIUM_ws.append(13)
	t_MEDIUM_hs.append(6)
	t_MEDIUM_tables.append(PackedByteArray([255, 255, 255, 255, 5, 255, 5, 255, 255, 255, 255, 255, 255, 255, 4, 255, 4, 255, 255, 255, 255, 255, 255, 5, 4, 255, 4, 5, 255, 255, 255, 255, 5, 255, 4, 255, 4, 255, 5, 255, 255, 255, 4, 255, 4, 4, 4, 255, 4, 255, 255, 255, 4, 255, 2, 3, 255, 3, 255, 255, 255, 255, 255, 2, 3, 3, 3, 2, 255, 255, 255, 255, 255, 255, 1, 1, 1, 255, 255, 255]))
	t_MEDIUM_ws.append(10)
	t_MEDIUM_hs.append(8)
	t_MEDIUM_tables.append(PackedByteArray([255, 5, 255, 255, 255, 255, 5, 255, 255, 255, 5, 255, 255, 4, 255, 5, 255, 255, 4, 255, 255, 5, 4, 255, 255, 4, 255, 4, 255, 5, 4, 255, 4, 4, 255, 255, 255, 2, 3, 3, 3, 2, 3, 255, 3, 3, 255, 255, 255, 255, 2, 3, 3, 2, 3, 3, 3, 2, 255, 255, 255, 255, 255, 1, 2, 1, 1, 2, 1, 255, 255, 255]))
	t_MEDIUM_ws.append(12)
	t_MEDIUM_hs.append(6)
	t_MEDIUM_tables.append(PackedByteArray([255, 255, 5, 255, 5, 255, 5, 255, 255, 255, 4, 255, 4, 3, 4, 255, 4, 255, 255, 2, 3, 3, 3, 3, 3, 2, 255, 255, 255, 2, 3, 3, 2, 3, 2, 255, 255, 255, 255, 1, 2, 1, 255, 255, 255]))
	t_MEDIUM_ws.append(9)
	t_MEDIUM_hs.append(5)
	t_MEDIUM_tables.append(PackedByteArray([255, 255, 255, 255, 5, 255, 255, 255, 255, 255, 5, 255, 255, 255, 255, 255, 255, 255, 255, 4, 255, 255, 255, 255, 5, 4, 255, 255, 255, 255, 255, 5, 255, 255, 4, 255, 255, 255, 5, 4, 255, 4, 255, 5, 255, 255, 4, 255, 5, 4, 255, 255, 255, 4, 4, 255, 4, 255, 4, 255, 255, 4, 4, 255, 4, 4, 255, 5, 4, 4, 255, 4, 4, 255, 255, 255, 2, 3, 255, 2, 3, 255, 3, 3, 255, 3, 3, 255, 3, 255, 255, 255, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 255, 255, 255, 255, 255, 1, 2, 1, 2, 2, 1, 2, 1, 255, 255, 255, 255]))
	t_MEDIUM_ws.append(15)
	t_MEDIUM_hs.append(8)
	t_MEDIUM_tables.append(PackedByteArray([255, 5, 255, 255, 255, 5, 255, 255, 255, 5, 255, 255, 255, 4, 255, 5, 255, 4, 255, 255, 5, 4, 255, 255, 255, 4, 255, 4, 255, 4, 255, 5, 4, 255, 4, 255, 255, 4, 4, 255, 4, 4, 255, 4, 4, 255, 4, 255, 255, 2, 3, 255, 3, 3, 2, 3, 3, 255, 3, 255, 255, 255, 2, 3, 3, 3, 3, 3, 2, 255, 255, 255, 255, 255, 255, 1, 2, 1, 2, 1, 255, 255, 255, 255]))
	t_MEDIUM_ws.append(12)
	t_MEDIUM_hs.append(7)
	TABLES.append(t_MEDIUM_tables)
	WS.append(t_MEDIUM_ws)
	HS.append(t_MEDIUM_hs)
	var t_HERO_tables: Array = []
	var t_HERO_ws: PackedInt32Array = PackedInt32Array()
	var t_HERO_hs: PackedInt32Array = PackedInt32Array()
	t_HERO_tables.append(PackedByteArray([255, 255, 255, 255, 255, 5, 255, 255, 255, 255, 5, 255, 255, 255, 255, 5, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 4, 255, 255, 255, 5, 4, 255, 255, 255, 255, 4, 255, 255, 255, 255, 255, 255, 255, 5, 255, 255, 4, 255, 255, 255, 5, 4, 255, 255, 5, 255, 4, 255, 255, 5, 255, 255, 255, 255, 4, 255, 5, 4, 255, 255, 5, 5, 4, 4, 255, 5, 4, 255, 255, 255, 4, 255, 255, 255, 255, 4, 255, 4, 4, 255, 255, 4, 4, 4, 4, 255, 4, 4, 255, 5, 255, 4, 255, 255, 255, 255, 4, 255, 4, 4, 255, 5, 4, 255, 3, 4, 255, 4, 4, 255, 4, 4, 4, 255, 255, 255, 255, 2, 255, 3, 2, 255, 3, 3, 255, 3, 2, 255, 3, 3, 255, 3, 3, 255, 3, 255, 255, 255, 255, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 3, 3, 3, 2, 255, 255, 255, 255, 255, 255, 1, 2, 1, 2, 2, 3, 3, 2, 2, 1, 2, 1, 2, 1, 255, 255, 255, 255, 255, 255, 255, 255, 255, 1, 255, 255, 255, 255, 255, 255, 255, 1, 255, 255, 255, 255, 255, 255]))
	t_HERO_ws.append(21)
	t_HERO_hs.append(10)
	t_HERO_tables.append(PackedByteArray([255, 255, 255, 255, 5, 255, 255, 255, 255, 255, 5, 255, 255, 255, 255, 255, 5, 255, 255, 255, 255, 255, 255, 255, 255, 4, 255, 255, 255, 255, 5, 4, 255, 255, 255, 255, 255, 4, 255, 255, 255, 255, 255, 255, 5, 255, 4, 255, 255, 255, 5, 4, 255, 4, 255, 255, 5, 255, 4, 255, 5, 255, 255, 255, 5, 255, 4, 4, 255, 255, 5, 4, 4, 255, 4, 4, 255, 4, 255, 4, 4, 255, 255, 255, 255, 4, 255, 4, 4, 255, 255, 4, 4, 4, 255, 4, 4, 255, 4, 255, 4, 4, 255, 5, 255, 255, 4, 255, 4, 4, 255, 5, 4, 255, 3, 4, 255, 4, 4, 255, 4, 4, 255, 4, 255, 255, 255, 2, 255, 3, 2, 255, 3, 3, 255, 3, 2, 255, 3, 2, 255, 3, 2, 3, 255, 255, 255, 255, 255, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 255, 255, 255, 255, 255, 1, 2, 1, 2, 2, 1, 2, 1, 2, 1, 2, 2, 1, 2, 1, 255, 255, 255, 255, 255, 255, 255, 255, 1, 255, 255, 255, 255, 255, 255, 255, 255, 255, 1, 255, 255, 255, 255, 255]))
	t_HERO_ws.append(21)
	t_HERO_hs.append(10)
	t_HERO_tables.append(PackedByteArray([255, 255, 255, 5, 255, 255, 255, 5, 255, 255, 255, 5, 255, 255, 255, 5, 255, 255, 255, 5, 255, 255, 255, 255, 255, 4, 255, 255, 5, 4, 255, 255, 255, 4, 255, 255, 5, 4, 255, 255, 255, 4, 255, 255, 255, 5, 255, 4, 255, 255, 4, 4, 255, 5, 255, 4, 255, 255, 4, 4, 255, 5, 255, 4, 255, 255, 255, 4, 255, 4, 4, 255, 4, 4, 255, 4, 255, 4, 4, 255, 4, 4, 255, 4, 255, 4, 4, 255, 255, 4, 255, 4, 4, 255, 4, 4, 255, 4, 255, 4, 4, 255, 4, 4, 255, 4, 255, 4, 4, 255, 255, 2, 3, 3, 2, 3, 3, 2, 3, 2, 3, 3, 2, 3, 3, 2, 3, 2, 3, 3, 255, 255, 255, 255, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 255, 255, 255, 255, 255, 255, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 2, 1, 255, 255, 255, 255]))
	t_HERO_ws.append(22)
	t_HERO_hs.append(8)
	t_HERO_tables.append(PackedByteArray([255, 5, 255, 255, 255, 255, 5, 255, 255, 255, 255, 5, 255, 255, 255, 255, 5, 255, 255, 255, 255, 255, 4, 255, 255, 255, 5, 4, 255, 255, 255, 255, 4, 255, 255, 255, 5, 4, 255, 255, 255, 255, 255, 4, 255, 255, 5, 4, 4, 255, 5, 255, 255, 4, 255, 255, 5, 4, 4, 255, 5, 255, 255, 255, 4, 4, 255, 4, 4, 4, 255, 4, 255, 4, 4, 255, 4, 4, 4, 255, 4, 255, 255, 255, 255, 2, 3, 255, 3, 3, 255, 3, 255, 3, 2, 3, 255, 3, 3, 255, 3, 255, 5, 255, 255, 255, 255, 2, 3, 3, 3, 3, 3, 2, 3, 3, 3, 2, 3, 3, 3, 2, 255, 255, 255, 255, 255, 255, 255, 1, 2, 1, 2, 1, 1, 2, 1, 2, 1, 2, 1, 1, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255]))
	t_HERO_ws.append(21)
	t_HERO_hs.append(8)
	TABLES.append(t_HERO_tables)
	WS.append(t_HERO_ws)
	HS.append(t_HERO_hs)
	var t_FLOWERS_tables: Array = []
	var t_FLOWERS_ws: PackedInt32Array = PackedInt32Array()
	var t_FLOWERS_hs: PackedInt32Array = PackedInt32Array()
	t_FLOWERS_tables.append(PackedByteArray([255, 10, 255, 10, 255, 10, 8, 10, 8, 10, 255, 10, 10, 10, 255, 255, 255, 2, 255, 255]))
	t_FLOWERS_ws.append(5)
	t_FLOWERS_hs.append(4)
	t_FLOWERS_tables.append(PackedByteArray([255, 8, 255, 8, 255, 255, 8, 8, 8, 255, 255, 255, 2, 255, 255]))
	t_FLOWERS_ws.append(5)
	t_FLOWERS_hs.append(3)
	t_FLOWERS_tables.append(PackedByteArray([10, 255, 8, 255, 10, 8, 8, 10, 8, 255, 255, 10, 10, 10, 255, 255, 255, 2, 255, 255]))
	t_FLOWERS_ws.append(5)
	t_FLOWERS_hs.append(4)
	t_FLOWERS_tables.append(PackedByteArray([255, 9, 255, 9, 9, 8, 9, 255, 255, 9, 9, 255, 255, 255, 2, 255]))
	t_FLOWERS_ws.append(4)
	t_FLOWERS_hs.append(4)
	TABLES.append(t_FLOWERS_tables)
	WS.append(t_FLOWERS_ws)
	HS.append(t_FLOWERS_hs)

static func stamp_table(layer: int, stamp: int) -> PackedByteArray:
	return TABLES[layer][stamp]
