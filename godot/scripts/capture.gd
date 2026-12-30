extends RefCounted
## Reusable deterministic capture helpers for the 480x270 HDR 2D pipeline.
## Use via: const Capture := preload("res://scripts/capture.gd")
##
## Capture model (verified on Godot 4.8, Forward+/Vulkan, HDR 2D, niri):
##  * With `display/window/stretch/mode="viewport"` the root viewport renders at
##    exactly 480x270 no matter how the compositor sizes the window, so
##    `root.get_texture().get_image()` is deterministic (480x270) even when niri
##    tiles the window to a different shape (the window is just letterboxed).
##  * On an HDR 2D viewport that image comes back as FORMAT_RGBH half floats in
##    LINEAR light (no sRGB transfer, values > 1 preserved). A PNG cannot store
##    that, so `save_png` applies the proper linear->sRGB curve (with an optional
##    gain) to produce an 8-bit PNG that looks like the on-screen blit.
##
## CLI args parsed by `parse_args` (passed after `--` to godot):
##   --capture <path>        save a capture to <path> and quit (exit code 0/1)
##   --capture-gain <g>      multiply linear values by g before encoding (default 1)
##   --capture-linear        skip the sRGB encode (byte = clamp(linear * 255))
##   --warmup <n>            frames to wait before grabbing (default 4)
##   --post <mode>           final | raw | tonemap | bloom  (see scripts/post_fx.gd)
##   --bloom-mode <mode>     mips | taps
##   --bloom-intensity <f>   override the bloom intensity uniform
##   --bloom-threshold <f>   override the bloom threshold uniform
##   --bloom-lods <n>        override the number of bloom pyramid levels (1..7)
##   --diag                  print settings / window / mouse-mapping diagnostics
##   --scale-test            exercise '+', '0' window scaling and report niri's answer
## Unknown args are ignored so other phases can add their own.

const FORMAT_NAMES := {
	Image.FORMAT_RGBH: "RGBH",
	Image.FORMAT_RGBAH: "RGBAH",
	Image.FORMAT_RGBF: "RGBF",
	Image.FORMAT_RGBAF: "RGBAF",
	Image.FORMAT_RGB8: "RGB8",
	Image.FORMAT_RGBA8: "RGBA8",
}


static func parse_args(argv: PackedStringArray) -> Dictionary:
	var out := {
		"capture": "",
		"capture_gain": 1.0,
		"capture_linear": false,
		"post": "final",
		"bloom_mode": "",
		"bloom_intensity": -1.0,
		"threshold": -1.0,
		"bloom_lods": -1,
		"warmup": 4,
		"diag": false,
		"scale_test": false,
	}
	var i := 0
	while i < argv.size():
		var arg := argv[i]
		var has_value := i + 1 < argv.size() and not argv[i + 1].begins_with("--")
		var value: String = argv[i + 1] if has_value else ""
		var step := 2 if has_value else 1
		match arg:
			"--capture":
				out["capture"] = value
				i += step
			"--capture-gain":
				out["capture_gain"] = value.to_float()
				i += step
			"--capture-linear":
				out["capture_linear"] = true
				i += 1
			"--post":
				out["post"] = value
				i += step
			"--bloom-mode":
				out["bloom_mode"] = value
				i += step
			"--bloom-intensity":
				out["bloom_intensity"] = value.to_float()
				i += step
			"--bloom-threshold":
				out["threshold"] = value.to_float()
				i += step
			"--bloom-lods":
				out["bloom_lods"] = value.to_int()
				i += step
			"--warmup":
				out["warmup"] = maxi(1, value.to_int())
				i += step
			"--diag":
				out["diag"] = true
				i += 1
			"--scale-test":
				out["scale_test"] = true
				i += 1
			_:
				i += 1
	return out


## Grabs the current frame of `viewport` (call after awaiting
## RenderingServer.frame_post_draw). Returns RGBH float data on HDR 2D viewports.
static func grab(viewport: Viewport) -> Image:
	return viewport.get_texture().get_image()


static func describe_image(img: Image) -> String:
	var fmt: String = FORMAT_NAMES.get(img.get_format(), "format %d" % img.get_format())
	return "%dx%d %s" % [img.get_width(), img.get_height(), fmt]


## Proper linear -> sRGB transfer (IEC 61966-2-1). Clamps to [0, 1].
static func srgb_encode(c: float) -> float:
	if c <= 0.0:
		return 0.0
	if c >= 1.0:
		return 1.0
	if c <= 0.0031308:
		return 12.92 * c
	return 1.055 * pow(c, 1.0 / 2.4) - 0.055


## Inverse of srgb_encode, for tests/tools.
static func srgb_decode(c: float) -> float:
	if c <= 0.0:
		return 0.0
	if c >= 1.0:
		return 1.0
	if c <= 0.04045:
		return c / 12.92
	return pow((c + 0.055) / 1.055, 2.4)


## Converts a captured (linear float) image into an 8-bit RGB image.
##   gain        linear multiplier applied before the transfer (use e.g. 0.125 to
##               fit HDR values up to 8.0 into a viewable PNG)
##   encode_srgb true: proper sRGB transfer (looks like the screen);
##               false: raw linear bytes (diagnostics only)
static func to_display_image(img: Image, gain: float = 1.0, encode_srgb: bool = true) -> Image:
	var f := Image.new()
	f.copy_from(img)
	if f.get_format() != Image.FORMAT_RGBAF:
		f.convert(Image.FORMAT_RGBAF)
	var w := f.get_width()
	var h := f.get_height()
	var src := f.get_data()   # RGBAF: 16 bytes per pixel, float32 little-endian
	var dst := PackedByteArray()
	dst.resize(w * h * 3)
	var o := 0
	for i in w * h:
		var base := i * 16
		for c in 3:
			var lin: float = src.decode_float(base + c * 4) * gain
			var v: float = srgb_encode(lin) if encode_srgb else clampf(lin, 0.0, 1.0)
			dst[o] = int(round(v * 255.0))
			o += 1
	return Image.create_from_data(w, h, false, Image.FORMAT_RGB8, dst)


## Saves the captured image as an 8-bit PNG (sRGB-encoded unless encode_srgb is false).
static func save_png(img: Image, path: String, gain: float = 1.0, encode_srgb: bool = true) -> Error:
	var out := to_display_image(img, gain, encode_srgb)
	return out.save_png(path)
