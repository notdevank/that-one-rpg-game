extends Node2D
class_name WorldTiles
## Terrain tile layer for the main world: draws baked 256×256 screen-space tiles
## (one ImageTexture per streamed tile) at world screen coordinates. Sits on the lowest
## world CanvasLayer (0) and is transformed by `WorldCamera.apply_to()`.

var tiles: Dictionary = {}  # Vector2i -> Texture2D


func _ready() -> void:
	texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	texture_repeat = CanvasItem.TEXTURE_REPEAT_DISABLED


func set_tile(key: Vector2i, tex: Texture2D) -> void:
	tiles[key] = tex
	queue_redraw()


func remove_tile(key: Vector2i) -> void:
	tiles.erase(key)
	queue_redraw()


func clear() -> void:
	tiles.clear()
	queue_redraw()


func tile_count() -> int:
	return tiles.size()


func _draw() -> void:
	for key in tiles:
		var tex: Texture2D = tiles[key]
		draw_texture_rect(tex, Rect2(float(key.x) * 256.0, float(key.y) * 256.0, 256.0, 256.0), false)
