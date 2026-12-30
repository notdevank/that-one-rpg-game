shader_type canvas_item;
render_mode unshaded;

// =============================================================================
// Final post-process pass — bloom + Khronos PBR Neutral tonemap (Bevy parity).
// =============================================================================
// Draws on a full-rect ColorRect on a high CanvasLayer (70) of the 480x270 HDR 2D
// root viewport. It reads the already-rendered linear HDR screen (values > 1 are
// preserved by `hint_screen_texture` under HDR 2D — verified, see
// docs/research/01b-pipeline-verification.md) and outputs LINEAR light; the
// engine applies the sRGB transfer function when the root viewport is blitted
// to the window.
//
// Order in Bevy (src/app.rs: configure_main_camera_hdr_bloom, bevy 0.20):
//   HDR scene -> Bloom { intensity 0.30, low_frequency_boost 0.40,
//   low_frequency_boost_curvature 0.55, high_pass_frequency 0.90,
//   prefilter { threshold 1.02, threshold_softness 0.28 }, Additive,
//   max_mip_dimension 512 } -> Tonemapping::KhronosPbrNeutral (exposure 1.0).
// The HUD lives on a higher CanvasLayer so text is never bloomed/tonemapped.
//
// BLOOM
//   Bevy builds a pyramid of 13-tap downsampled, prefiltered mips (mip 0 at half
//   resolution) and up-samples them additively with a 3x3 tent. The weight with
//   which a pyramid level `m` (0 = highest frequency) reaches the final image is
//       weight(0) = intensity
//       weight(m) = intensity * prod_{j=1..m} blend_factor(j, max_mip)
//   (bevy_post_process/src/bloom/mod.rs :: compute_blend_factor).
//   Two single-pass ways of evaluating that sum are provided:
//     bloom_mode 0 "taps" (DEFAULT) — hybrid:
//        * levels 0..2 (cells of 2, 4, 8 px): 13-tap kernels on the full-res
//          screen, thresholded before averaging (threshold-then-blur, Bevy's
//          order). Level 0 is Bevy's first downsample exactly: 13 taps at
//          half-res spacing, Karis-average firefly limiting of the five groups,
//          soft threshold (bloom.wesl). Levels 1-2 re-use the 13-tap shape at
//          4 and 8 px spacing, thresholding every tap. These levels carry ~84%
//          of the bloom energy and make small highlights and 1.3-8.0 values bloom.
//        * levels 3..6 (weights 0.037 .. 0.011): Godot's Gaussian screen-mip
//          pyramid (textureLod LOD m). Sparse 13-tap kernels at 16-128 px
//          spacing would turn each small bright spot into discrete ghost blobs
//          far away from it; the mips are smooth. Threshold-after-blur dilutes
//          small features here, but these levels only matter for large bright
//          areas. Cost: 39 screen taps + 4 mip taps per pixel.
//     bloom_mode 1 "mips": all levels from the screen mip pyramid (1 tap per
//        level, 7 taps). Godot builds that chain when a canvas shader declares
//        `hint_screen_texture, filter_linear_mipmap`: a Gaussian-blur pyramid
//        generated from the current frame's screen (before this rect) every
//        frame (renderer_rd/storage_rd/texture_storage.cpp ::
//        render_target_copy_to_back_buffer -> gaussian_blur). It preserves HDR
//        > 1. The LODs are wider than Bevy's mips (LOD 1 ~ sigma 4.5 px), so
//        LOD l stands in for Bevy level l-1. Because the mips blur the
//        UNthresholded screen, thresholding them ("threshold-after-blur") kills
//        halos a few pixels away from 2.0-3.0 patches (measured: a 2.0 patch
//        has no halo 3 px out, a 3.0 colored patch none at all); only very hot
//        areas glow. Kept as a cheap option/diagnostic, not the default.
//   Known approximation gaps: levels 1-2 threshold per tap instead of
//   thresholding once at level 0 and blurring afterwards; the tent-upsampling
//   of Bevy's chain is replaced by 13-tap shapes; coarse levels lose energy of
//   small highlights. Halos of 6x6 hot spots are still slightly quantised by
//   the 13-tap pattern (visible in the amplified diff). Tune / replace with a
//   multi-pass SubViewport chain against a Bevy reference capture (01b, open).
//
// TONEMAP
//   Khronos PBR Neutral, canonical formula (MIT, Khronos Group):
//   https://github.com/KhronosGroup/ToneMapping/blob/main/PBR_Neutral/pbrNeutral.glsl
//   Identical to Bevy 0.20 crates/bevy_core_pipeline/src/tonemapping.wesl ::
//   tonemapping_pbr_neutral. It is NOT the identity below 0.8: the toe subtracts
//   a fixed 0.04 from colours whose min channel >= 0.08 (0.80 -> 0.76) and uses
//   6.25*x^2 below 0.08; compression starts when the max channel reaches 0.76.
// =============================================================================

// The HDR screen. filter_linear_mipmap makes Godot build the blur-mip pyramid
// (only byte-for-byte needed by bloom_mode 1); the post pass draws at 1:1 so
// linear magnification never matters.
uniform sampler2D screen_tex : hint_screen_texture, filter_linear_mipmap, repeat_disable;

// --- Tonemap / output --------------------------------------------------------
uniform bool tonemap_enabled = true;      // false = pass linear HDR through (diagnostics)
uniform float exposure = 1.0;             // linear multiplier before the tonemap (Bevy: 2^exposure, default 1.0)

// --- Bloom (defaults = Bevy's Bloom settings in src/app.rs) -----------------
// 0 = multi-scale 13-tap fallback (DEFAULT: threshold-then-blur, no mips)
// 1 = screen-texture mip pyramid (threshold-after-blur; cheap, weak halos)
uniform int bloom_mode : hint_range(0, 1) = 0;
uniform float bloom_intensity = 0.30;
uniform float bloom_threshold = 1.02;
uniform float bloom_threshold_softness = 0.28;
uniform float bloom_low_frequency_boost = 0.40;
uniform float bloom_low_frequency_boost_curvature = 0.55;
uniform float bloom_high_pass_frequency = 0.90;
// Bevy: (max_mip_dimension.ilog2() - 1) - 1 = 7 for 512; used to normalize levels.
uniform float bloom_max_mip = 7.0;
// Number of pyramid levels summed (1..7). Bevy level m = 0..6; level 7 adds
// ~2% and only widens the glow. (LOD 8 of the 480x270 screen chain samples as
// NaN on the NVIDIA/Vulkan driver tested, so 7 is the safe maximum for mips.)
uniform int bloom_lods : hint_range(1, 7) = 7;
// Size in pixels of the screen being sampled (480x270). Only the 13-tap mode
// needs it to space its taps; a uniform keeps that independent of the window
// size (niri may tile the window to any shape).
uniform vec2 screen_size = vec2(480.0, 270.0);

const float MAX_SCREEN_LOD = 7.0;

// Bevy bloom.wesl :: soft_threshold — threshold with a quadratic soft knee.
// `knee = threshold * softness`; samples below threshold - knee contribute 0.
vec3 soft_threshold(vec3 c) {
	float brightness = max(c.r, max(c.g, c.b));
	float knee = bloom_threshold * bloom_threshold_softness;
	float soft = clamp(brightness - (bloom_threshold - knee), 0.0, 2.0 * knee);
	soft = soft * soft * (0.25 / (knee + 0.00001));
	float contribution = max(brightness - bloom_threshold, soft) / max(brightness, 0.00001);
	return c * contribution;
}

// Bevy bloom/mod.rs :: compute_blend_factor — additive-mode blend factor for the
// up-sampling step of pyramid level `mip` (mip > 0; mip 0 is the final composite
// with factor == bloom_intensity).
float blend_factor(float mip, float max_mip) {
	float t = mip / max_mip;
	float lf_boost = (1.0 - pow(1.0 - t, 1.0 / (1.0 - bloom_low_frequency_boost_curvature))) * bloom_low_frequency_boost;
	float high_pass_lq = 1.0 - clamp((t - bloom_high_pass_frequency) / bloom_high_pass_frequency, 0.0, 1.0);
	return (bloom_intensity + lf_boost) * high_pass_lq;
}

// --- Mode 0 (default): multi-scale 13-tap, threshold-then-blur ----------------
// 13-tap weights from Bevy bloom.wesl :: sample_input_13_tap (Call of Duty slide
// 153): corners 1/32, edges 1/16, centre + inner 4 at 1/8. Offsets in spacing
// units: corners (±2,±2), edges (±2,0)/(0,±2), inner (±1,±1).
//
// Level 0 reproduces Bevy's FIRST downsample exactly: 13 raw taps, Karis-average
// firefly limiting of the five groups, then the soft threshold (Bevy applies
// the threshold to this half-res sample). Without the Karis average a 2.0/4.0/
// 8.0 patch blooms ~1.4-1.7x too brightly compared with Bevy.
float karis_average(vec3 c) {
	// Bevy: luminance (Rec.709) / 4, then 1 / (1 + luma) (input is pre-scaled by the tap weight)
	float luma = dot(c, vec3(0.2126, 0.7152, 0.0722)) / 4.0;
	return 1.0 / (1.0 + luma);
}

vec3 bloom_level0(vec2 uv, vec2 sp) {
	vec3 a = texture(screen_tex, uv + sp * vec2(-2.0, 2.0)).rgb;
	vec3 b = texture(screen_tex, uv + sp * vec2(0.0, 2.0)).rgb;
	vec3 c = texture(screen_tex, uv + sp * vec2(2.0, 2.0)).rgb;
	vec3 d = texture(screen_tex, uv + sp * vec2(-2.0, 0.0)).rgb;
	vec3 e = texture(screen_tex, uv).rgb;
	vec3 f = texture(screen_tex, uv + sp * vec2(2.0, 0.0)).rgb;
	vec3 g = texture(screen_tex, uv + sp * vec2(-2.0, -2.0)).rgb;
	vec3 h = texture(screen_tex, uv + sp * vec2(0.0, -2.0)).rgb;
	vec3 i = texture(screen_tex, uv + sp * vec2(2.0, -2.0)).rgb;
	vec3 j = texture(screen_tex, uv + sp * vec2(-1.0, 1.0)).rgb;
	vec3 k = texture(screen_tex, uv + sp * vec2(1.0, 1.0)).rgb;
	vec3 l = texture(screen_tex, uv + sp * vec2(-1.0, -1.0)).rgb;
	vec3 m = texture(screen_tex, uv + sp * vec2(1.0, -1.0)).rgb;
	vec3 g0 = (a + b + d + e) * (0.125 / 4.0);
	vec3 g1 = (b + c + e + f) * (0.125 / 4.0);
	vec3 g2 = (d + e + g + h) * (0.125 / 4.0);
	vec3 g3 = (e + f + h + i) * (0.125 / 4.0);
	vec3 g4 = (j + k + l + m) * (0.5 / 4.0);
	g0 *= karis_average(g0);
	g1 *= karis_average(g1);
	g2 *= karis_average(g2);
	g3 *= karis_average(g3);
	g4 *= karis_average(g4);
	vec3 sample_color = g0 + g1 + g2 + g3 + g4;
	// Bevy clamps to [0.0001, max] before thresholding (black boxes / NaN guard).
	sample_color = clamp(sample_color, vec3(0.0001), vec3(3.40282347E+37));
	return soft_threshold(sample_color);
}

// Levels 1-2 (spacing 4, 8 px): the same 13-tap shape, but every tap is
// thresholded before averaging. Bevy instead thresholds once at level 0 and only
// blurs afterwards; thresholding per tap here keeps small highlights blooming,
// which is the known approximation gap (see docs/research/01b).
vec3 tap13_thresholded(vec2 uv, vec2 sp) {
	vec3 corner = soft_threshold(texture(screen_tex, uv + sp * vec2(-2.0, 2.0)).rgb)
			+ soft_threshold(texture(screen_tex, uv + sp * vec2(2.0, 2.0)).rgb)
			+ soft_threshold(texture(screen_tex, uv + sp * vec2(-2.0, -2.0)).rgb)
			+ soft_threshold(texture(screen_tex, uv + sp * vec2(2.0, -2.0)).rgb);
	vec3 edge = soft_threshold(texture(screen_tex, uv + sp * vec2(0.0, 2.0)).rgb)
			+ soft_threshold(texture(screen_tex, uv + sp * vec2(-2.0, 0.0)).rgb)
			+ soft_threshold(texture(screen_tex, uv + sp * vec2(2.0, 0.0)).rgb)
			+ soft_threshold(texture(screen_tex, uv + sp * vec2(0.0, -2.0)).rgb);
	vec3 inner = soft_threshold(texture(screen_tex, uv).rgb)
			+ soft_threshold(texture(screen_tex, uv + sp * vec2(-1.0, 1.0)).rgb)
			+ soft_threshold(texture(screen_tex, uv + sp * vec2(1.0, 1.0)).rgb)
			+ soft_threshold(texture(screen_tex, uv + sp * vec2(-1.0, -1.0)).rgb)
			+ soft_threshold(texture(screen_tex, uv + sp * vec2(1.0, -1.0)).rgb);
	return corner * 0.03125 + edge * 0.0625 + inner * 0.125;
}

vec3 bloom_from_taps(vec2 uv) {
	vec3 sum = vec3(0.0);
	float weight = bloom_intensity;   // Bevy level 0: final composite factor
	for (int m = 0; m < 7; m++) {
		if (m >= bloom_lods) {
			break;
		}
		if (m > 0) {
			weight *= blend_factor(float(m), bloom_max_mip);
		}
		if (m <= 2) {
			// Near levels (cells of 2, 4, 8 px): 13-tap taps on the full-res screen,
			// thresholded per tap so small bright features still bloom.
			// Bevy pyramid level m is sampled on a grid of 2^(m+1)-pixel cells.
			vec2 sp = (1.0 / screen_size) * exp2(float(m) + 1.0);
			if (m == 0) {
				sum += bloom_level0(uv, sp) * weight;
			} else {
				sum += tap13_thresholded(uv, sp) * weight;
			}
		} else {
			// Far levels (m = 3..6, weights 0.037 .. 0.011): sparse 13-tap taps at
			// 16..128 px spacing turn small bright spots into discrete ghost blobs
			// far from their source, so use Godot's smooth Gaussian screen-mip
			// pyramid (LOD m) instead. Threshold-after-blur dilutes small features
			// here, but these levels only matter for large bright areas.
			vec3 s = textureLod(screen_tex, uv, min(float(m), MAX_SCREEN_LOD)).rgb;
			sum += soft_threshold(s) * weight;
		}
	}
	return sum;
}

// --- Mode 1: Godot screen mip chain (Gaussian blur pyramid) -------------------
vec3 bloom_from_mips(vec2 uv) {
	vec3 sum = vec3(0.0);
	float weight = bloom_intensity;   // Bevy level 0: final composite factor
	for (int l = 1; l <= 7; l++) {
		if (l > bloom_lods) {
			break;
		}
		if (l > 1) {
			// This sample stands in for Bevy pyramid level (l - 1).
			weight *= blend_factor(float(l - 1), bloom_max_mip);
		}
		vec3 s = textureLod(screen_tex, uv, min(float(l), MAX_SCREEN_LOD)).rgb;
		sum += soft_threshold(s) * weight;
	}
	return sum;
}

// Khronos PBR Neutral tone mapper (canonical). Input: linear Rec.709, >= 0.
// Output: linear Rec.709 in [0, 1].
vec3 pbr_neutral(vec3 color_in) {
	const float start_compression = 0.8 - 0.04;
	const float desaturation = 0.15;

	float x = min(color_in.r, min(color_in.g, color_in.b));
	float offset = x < 0.08 ? x - 6.25 * x * x : 0.04;
	vec3 color = color_in - offset;

	float peak = max(color.r, max(color.g, color.b));
	if (peak < start_compression) {
		return color;
	}
	float d = 1.0 - start_compression;
	float new_peak = 1.0 - d * d / (peak + d - start_compression);
	color *= new_peak / peak;
	float g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
	return mix(color, vec3(new_peak), g);
}

void fragment() {
	vec2 uv = SCREEN_UV;
	vec3 color = texture(screen_tex, uv).rgb;

	if (bloom_intensity > 0.0) {
		if (bloom_mode == 0) {
			color += bloom_from_taps(uv);
		} else {
			color += bloom_from_mips(uv);
		}
	}

	color *= exposure;
	if (tonemap_enabled) {
		color = pbr_neutral(max(color, vec3(0.0)));
	}

	COLOR = vec4(color, 1.0);
}
