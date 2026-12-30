extends RefCounted
## Art helpers for the fixed-scene player (and the later 8-dir pack world phase).
##
## 1. Contact shadows. `shadow_frame(level)` is an exact port of
##    `player_art::shadow_frame` (src/player_art.rs:321-357): level 0 = 18x6, 1 = 14x5,
##    2 = 10x4, soft dark alpha bands 104/76/44 of RGB [12, 18, 28]. `shadow_textures()`
##    prefers the baked golden PNGs (`shadow_0.png`, `shadow_1.png`, `shadow_2.png`)
##    and falls back to the procedural bytes when they are absent, so the player works
##    with or without the reference dump.
##
## 2. 8-dir pack atlas (NOT used by the fixed-scene player; kept for the smooth-terrain
##    world phase). The reference dump (godot/tools/ref_dump, `ref_dump player`) writes
##    godot/tests/golden/player/:
##      manifest.json  schema "pixel_water_sim.player_golden/v1"
##      atlas.png      120x3328, cell 20x32, row = anim_index*8 + dir_index, col = frame
##      shadow_0..2.png
##    Manifest keys used here (all optional / tolerant):
##      "cell": [w, h]            or "atlas": {"cell_w", "cell_h", "cols", "rows"}
##      "anims": [{name, index, frames, looping, ...}]  (or a dict name -> {...})
##      "dirs":  [{index, name, ...}]  (8 entries, clockwise from Down)
##      "atlas": {"png": "atlas.png", ...}
##    Clip frame counts / order of PlayerAnim::ALL (src/player_art.rs:119-133):
##      Idle 4, IdleBlink 1, IdleLook 2, Walk 6, Run 6, Turn 2, JumpTakeoff 2,
##      JumpRise 1, JumpApex 1, JumpFall 2, Land 2, SwimIdle 4, Swim 6
##    Dir8 order: down, down_left, left, up_left, up, up_right, right, down_right.

const SHADOW_DIRS: Array = ["res://assets/player", "res://tests/golden/player"]
const SHADOW_NAMES: Array = ["shadow_0.png", "shadow_1.png", "shadow_2.png"]
const SHADOW_SIZES: Array = [[18, 6], [14, 5], [10, 4]]
const SHADOW_RGB: Array = [12, 18, 28]

const ATLAS_MANIFESTS: Array = [
	"res://assets/player/player_manifest.json",
	"res://assets/player/manifest.json",
	"res://tests/golden/player/manifest.json",
]
const DIR_NAMES: Array = [
	"down", "down_left", "left", "up_left", "up", "up_right", "right", "down_right",
]
const ANIM_NAMES: Array = [
	"Idle", "IdleBlink", "IdleLook", "Walk", "Run", "Turn", "JumpTakeoff", "JumpRise",
	"JumpApex", "JumpFall", "Land", "SwimIdle", "Swim",
]
const ANIM_FRAMES: Array = [4, 1, 2, 6, 6, 2, 2, 1, 1, 2, 2, 4, 6]


# ======================================================================================
# Contact shadows
# ======================================================================================

## Procedural contact shadow: PackedByteArray RGBA8, row-major, size SHADOW_SIZES[level].
## Port of player_art::shadow_frame (src/player_art.rs:324-357).
static func shadow_frame(level: int) -> PackedByteArray:
	var lv: int = clampi(level, 0, 2)
	var w: int = SHADOW_SIZES[lv][0]
	var h: int = SHADOW_SIZES[lv][1]
	var pixels := PackedByteArray()
	pixels.resize(w * h * 4)
	var cx: float = float(w) * 0.5
	var cy: float = float(h) * 0.5
	var r: int = SHADOW_RGB[0]
	var g: int = SHADOW_RGB[1]
	var b: int = SHADOW_RGB[2]
	for y in range(h):
		for x in range(w):
			var dx: float = (float(x) + 0.5 - cx) / (cx + 0.4)
			var dy: float = (float(y) + 0.5 - cy) / (cy + 0.32)
			var d: float = dx * dx + dy * dy
			if d <= 1.0:
				var a: int = 104
				if d >= 0.78:
					a = 44
				elif d >= 0.42:
					a = 76
				var i: int = (y * w + x) * 4
				pixels[i] = r
				pixels[i + 1] = g
				pixels[i + 2] = b
				pixels[i + 3] = a
	return pixels


static func _find_shadow_dir() -> String:
	for dir in SHADOW_DIRS:
		if FileAccess.file_exists(dir + "/" + SHADOW_NAMES[0]):
			return dir
	return ""


static func _load_texture_png(path: String) -> ImageTexture:
	if not FileAccess.file_exists(path):
		return null
	var bytes := FileAccess.get_file_as_bytes(path)
	if bytes.size() == 0:
		return null
	var img := Image.new()
	if img.load_png_from_buffer(bytes) != OK:
		return null
	return ImageTexture.create_from_image(img)


## The three contact-shadow textures (18x6, 14x5, 10x4). Uses the baked golden PNGs in
## res://assets/player/ or res://tests/golden/player/ when present (exact player_art art),
## else builds them from `shadow_frame()`. Returns an Array of ImageTexture.
static func shadow_textures() -> Array:
	var out: Array = []
	var dir: String = _find_shadow_dir()
	for level in range(3):
		var tex: ImageTexture = null
		if dir != "":
			tex = _load_texture_png(dir + "/" + SHADOW_NAMES[level])
		if tex == null:
			var w: int = SHADOW_SIZES[level][0]
			var h: int = SHADOW_SIZES[level][1]
			var img := Image.create_from_data(w, h, false, Image.FORMAT_RGBA8, shadow_frame(level))
			tex = ImageTexture.create_from_image(img)
		out.append(tex)
	return out


# ======================================================================================
# 8-dir pack atlas (world phase; tolerant loader)
# ======================================================================================

## Finds and parses a pack manifest. Returns {} when none exists. The returned dictionary
## is the parsed JSON plus "_path" (manifest path) and "_dir" (its directory).
static func load_manifest(path: String = "") -> Dictionary:
	var candidates: Array = []
	if path != "":
		candidates.append(path)
	else:
		candidates = ATLAS_MANIFESTS.duplicate()
	for p in candidates:
		if not FileAccess.file_exists(p):
			continue
		var text := FileAccess.get_file_as_string(p)
		var parsed = JSON.parse_string(text)
		if parsed is Dictionary:
			var m: Dictionary = parsed
			m["_path"] = p
			m["_dir"] = p.get_base_dir()
			return m
	return {}


## [w, h] of one atlas cell, accepting "cell": [w, h] or atlas.cell_w/cell_h.
static func cell_size(manifest: Dictionary) -> Vector2i:
	var atlas = manifest.get("atlas", {})
	if atlas is Dictionary and atlas.has("cell_w") and atlas.has("cell_h"):
		return Vector2i(int(atlas["cell_w"]), int(atlas["cell_h"]))
	var cell = manifest.get("cell", [20, 32])
	if cell is Array and cell.size() >= 2:
		return Vector2i(int(cell[0]), int(cell[1]))
	return Vector2i(20, 32)


## Atlas grid: {cols, rows, cell_w, cell_h}. Derived from the manifest when present.
static func atlas_grid(manifest: Dictionary) -> Dictionary:
	var cell: Vector2i = cell_size(manifest)
	var atlas = manifest.get("atlas", {})
	var cols: int = 0
	var rows: int = 0
	if atlas is Dictionary:
		cols = int(atlas.get("cols", 0))
		rows = int(atlas.get("rows", 0))
	if cols <= 0:
		for a in anims_list(manifest):
			cols = maxi(cols, int(a.get("frames", 0)))
		if cols <= 0:
			cols = int(ANIM_FRAMES.max())
	if rows <= 0:
		rows = anims_list(manifest).size() * 8
	return {"cols": cols, "rows": rows, "cell_w": cell.x, "cell_h": cell.y}


## Normalised clip list [{name, index, frames, looping}] (accepts array or dict form).
static func anims_list(manifest: Dictionary) -> Array:
	var out: Array = []
	var anims = manifest.get("anims", [])
	if anims is Array:
		for a in anims:
			if a is Dictionary:
				out.append({
					"name": str(a.get("name", "")),
					"index": int(a.get("index", out.size())),
					"frames": int(a.get("frames", 1)),
					"looping": bool(a.get("looping", false)),
				})
	elif anims is Dictionary:
		var names: Array = anims.keys()
		names.sort()
		for n in names:
			var a = anims[n]
			if a is Dictionary:
				out.append({
					"name": str(n),
					"index": int(a.get("index", out.size())),
					"frames": int(a.get("frames", 1)),
					"looping": bool(a.get("looping", false)),
				})
	out.sort_custom(func(x, y): return int(x["index"]) < int(y["index"]))
	return out


## Clip frame count by name: manifest value, else the PlayerAnim::frame_count table.
static func clip_frames(manifest: Dictionary, anim_name: String) -> int:
	for a in anims_list(manifest):
		if str(a["name"]).to_lower() == anim_name.to_lower():
			return int(a["frames"])
	var idx: int = ANIM_NAMES.find(anim_name)
	return int(ANIM_FRAMES[idx]) if idx >= 0 else 1


## Region of one frame: row = anim_index*8 + dir_index, col = frame (wraps by frame count).
## `anim` may be a clip name, or an index. Returns Rect2() when the manifest is empty.
static func frame_region(manifest: Dictionary, anim, dir_index: int, frame: int) -> Rect2:
	if manifest.is_empty():
		return Rect2()
	var grid: Dictionary = atlas_grid(manifest)
	var anim_index: int = -1
	var frames: int = 1
	if anim is String:
		var n: int = 0
		for a in anims_list(manifest):
			if str(a["name"]).to_lower() == anim.to_lower():
				anim_index = int(a["index"])
				frames = int(a["frames"])
				break
			n += 1
		if anim_index < 0:
			anim_index = ANIM_NAMES.find(anim)
			frames = clip_frames(manifest, anim)
	else:
		anim_index = int(anim)
		for a in anims_list(manifest):
			if int(a["index"]) == anim_index:
				frames = int(a["frames"])
				break
	if anim_index < 0:
		return Rect2()
	var f: int = posmod(frame, maxi(frames, 1))
	var row: int = anim_index * 8 + clampi(dir_index, 0, 7)
	return Rect2(float(f * int(grid["cell_w"])), float(row * int(grid["cell_h"])), float(grid["cell_w"]), float(grid["cell_h"]))


## Loads the atlas texture named by the manifest ("atlas.png" beside manifest.json).
## Returns null when missing.
static func atlas_texture(manifest: Dictionary) -> ImageTexture:
	if manifest.is_empty():
		return null
	var dir: String = str(manifest.get("_dir", ""))
	var atlas = manifest.get("atlas", {})
	var png: String = "atlas.png"
	if atlas is Dictionary and atlas.has("png"):
		png = str(atlas["png"])
	var tex: ImageTexture = _load_texture_png(dir + "/" + png)
	if tex == null:
		tex = _load_texture_png(dir + "/atlas.png")
	return tex
