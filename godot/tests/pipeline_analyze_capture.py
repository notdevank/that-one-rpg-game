#!/usr/bin/env python3
"""Analyse windowed captures of the 480x270 HDR 2D pipeline test card.

Companion to scripts/test_card.gd (the card layout below mirrors its constants)
and docs/research/01b-pipeline-verification.md.

Usage:
    python3 tests/pipeline_analyze_capture.py final /tmp/scaffold_capture.png
    python3 tests/pipeline_analyze_capture.py raw   /tmp/scaffold_capture_raw.png --gain 0.125

`final` = the real pipeline (bloom + Khronos PBR Neutral tonemap), PNG saved with
the linear->sRGB curve. `raw` = `--post raw --capture-gain 0.125` (linear HDR
screen passthrough, scaled by 0.125 so 0..8 maps to 0..1) — proves values > 1
survive the post pass's screen sampling.

Exit code 0 = all checks passed, 1 = at least one failed.
"""
from __future__ import annotations

import argparse
import sys

from PIL import Image

# ---------------------------------------------------------------------------
# Card layout (must match scripts/test_card.gd). All values are LINEAR light.
# ---------------------------------------------------------------------------
W, H = 480, 270
BG = (0.015, 0.015, 0.02)
CHECKER_RECT = (8, 8, 64, 48)
CHECKER_LIGHT = 0.85
CHECKER_DARK = 0.02
LINE = 0.90
V_LINES = (12, 15, 18, 21)          # y 66..110
H_LINES = (66, 69, 72, 75)          # x 12..40
DIAG_FROM, DIAG_TO = (48, 66), (100, 118)
BAND_W, BAND_H = 36, 20
GREY_BANDS = (8, 128)
GREY_VALUES = (0.02, 0.04, 0.08, 0.10, 0.20, 0.40, 0.60, 0.76, 0.80, 1.00)
COLOR_BANDS = (8, 152)
COLOR_VALUES = (
    (0.80, 0.20, 0.20), (0.20, 0.80, 0.20), (0.20, 0.20, 0.80),
    (0.80, 0.80, 0.20), (0.80, 0.20, 0.80), (0.20, 0.80, 0.80),
    (0.76, 0.76, 0.76), (1.00, 0.50, 0.20), (0.90, 0.90, 0.90),
)
HOT_POS = (8, 180)
HOT_SIZE, HOT_STEP = 16, 28
HOT_VALUES = (
    (0.70, 0.70, 0.70), (0.95, 0.95, 0.95), (1.30, 1.30, 1.30),
    (2.00, 2.00, 2.00), (4.00, 4.00, 4.00), (8.00, 8.00, 8.00),
    (3.00, 0.60, 0.20), (0.30, 0.60, 3.00),
)
# Small isolated features in the top-right: (x, y, w, h, value)
SMALL = (
    (250, 20, 2, 2, (3.0, 3.0, 3.0)),
    (262, 20, 1, 1, (4.0, 4.0, 4.0)),
    (266, 20, 1, 1, (8.0, 8.0, 8.0)),
    (274, 20, 3, 3, (2.0, 2.0, 2.0)),
    (290, 18, 6, 6, (1.5, 1.5, 1.5)),
    (306, 18, 6, 6, (1.05, 1.05, 1.05)),
    (322, 18, 6, 6, (1.30, 1.30, 1.30)),
    (338, 18, 6, 6, (0.70, 0.70, 0.70)),
)
BLACK_STRIP = (0, 250, 480, 20)


# ---------------------------------------------------------------------------
# Colour maths
# ---------------------------------------------------------------------------
def srgb_encode(c: float) -> float:
    c = min(max(c, 0.0), 1.0)
    return 12.92 * c if c <= 0.0031308 else 1.055 * c ** (1.0 / 2.4) - 0.055


def srgb_decode(c: float) -> float:
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def pbr_neutral(rgb):
    """Khronos PBR Neutral tone mapper (canonical formula, see the shader)."""
    start_compression = 0.8 - 0.04
    desaturation = 0.15
    r, g, b = rgb
    x = min(r, g, b)
    offset = x - 6.25 * x * x if x < 0.08 else 0.04
    r, g, b = r - offset, g - offset, b - offset
    peak = max(r, g, b)
    if peak < start_compression:
        return (r, g, b)
    d = 1.0 - start_compression
    new_peak = 1.0 - d * d / (peak + d - start_compression)
    r, g, b = r * new_peak / peak, g * new_peak / peak, b * new_peak / peak
    gg = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0)
    return tuple(c + (new_peak - c) * gg for c in (r, g, b))


def to_byte(lin: float) -> int:
    return int(round(srgb_encode(lin) * 255.0))


def grey(v: float):
    return (v, v, v)


def pbr_byte(rgb):
    return tuple(to_byte(c) for c in pbr_neutral(rgb))


# ---------------------------------------------------------------------------
# Check framework
# ---------------------------------------------------------------------------
class Checker:
    def __init__(self) -> None:
        self.passed = 0
        self.failed = 0

    def check(self, cond: bool, label: str, detail: str = "") -> bool:
        if cond:
            self.passed += 1
        else:
            self.failed += 1
            print(f"  FAIL {label}" + (f"  [{detail}]" if detail else ""))
        return cond


def bytes_close(a, b, tol: int) -> bool:
    if isinstance(b, (int, float)):
        b = (b,)
    if isinstance(a, (int, float)):
        a = (a,)
    return len(a) == len(b) and all(abs(int(x) - int(y)) <= tol for x, y in zip(a, b))


def lin(pix) -> tuple:
    return tuple(srgb_decode(c / 255.0) for c in pix[:3])


def analyse_final(img: Image.Image, ck: Checker) -> None:
    px = img.load()
    ck.check(img.size == (W, H), "capture is 480x270", str(img.size))
    bg_b = pbr_byte(BG)

    # --- 1. checkerboard: every pixel alternates light/dark, nothing in between
    x0, y0, cw, ch = CHECKER_RECT
    light_b = pbr_byte(grey(CHECKER_LIGHT))
    dark_b = pbr_byte(grey(CHECKER_DARK))
    bad = 0
    for y in range(y0, y0 + ch):
        for x in range(x0, x0 + cw):
            exp = light_b if ((x - x0) + (y - y0)) % 2 == 0 else dark_b
            if not bytes_close(px[x, y], exp, 2):
                bad += 1
    ck.check(bad == 0, "1-px checkerboard is exact (nearest + no blur): every pixel equals tonemap(0.85) or tonemap(0.02)", f"{bad} mismatching pixels")

    # --- 2. single-pixel lines
    on_b = pbr_byte(grey(LINE))
    row_bad = []
    for x in range(10, 24):
        exp = on_b if x in V_LINES else bg_b
        if not bytes_close(px[x, 90], exp, 2):
            row_bad.append((x, px[x, 90][:3], exp))
    ck.check(not row_bad, "vertical 1-px lines at x=12,15,18,21 stay 1 px wide at y=90", str(row_bad[:3]))
    col_bad = []
    for y in range(62, 80):
        exp = on_b if y in H_LINES else bg_b
        if not bytes_close(px[30, y], exp, 2):
            col_bad.append((y, px[30, y][:3], exp))
    ck.check(not col_bad, "horizontal 1-px lines at y=66,69,72,75 stay 1 px tall at x=30", str(col_bad[:3]))
    diag_bad = 0
    steps = DIAG_TO[0] - DIAG_FROM[0] + 1
    for i in range(steps):
        x, y = DIAG_FROM[0] + i, DIAG_FROM[1] + i
        if not bytes_close(px[x, y], on_b, 2) or not bytes_close(px[x + 1, y], bg_b, 2):
            diag_bad += 1
    ck.check(diag_bad == 0, "45-degree 1-px diagonal: on-pixels are bright, the neighbour one step right is background", f"{diag_bad} bad steps")

    # --- 3. grey bands vs Khronos PBR Neutral (bands 0..7 are below the shoulder)
    band_bad = []
    for i, v in enumerate(GREY_VALUES):
        cx, cy = GREY_BANDS[0] + i * BAND_W + 18, GREY_BANDS[1] + 10
        got = px[cx, cy]
        if i <= 8:
            exp = pbr_byte(grey(v))
            if not bytes_close(got, exp, 2):
                band_bad.append((i, v, tuple(got[:3]), exp))
        else:  # band 9 = 1.0, plus a little bloom (measured ~0.875 linear)
            l = lin(got)
            if not (0.855 <= l[0] <= 0.895 and abs(l[0] - l[1]) < 0.004):
                band_bad.append((i, v, tuple(got[:3]), "linear 0.855..0.895"))
    ck.check(not band_bad, "10 grey bands match the Khronos PBR Neutral curve (0.80->0.76; 1.0->~0.875 with bloom)", str(band_bad[:4]))
    # explicit 'values <= 0.8 stay un-compressed' checks
    for i in range(8):
        v = GREY_VALUES[i]
        got_lin = lin(px[GREY_BANDS[0] + i * BAND_W + 18, GREY_BANDS[1] + 10])[0]
        exp = pbr_neutral(grey(v))[0]
        ck.check(abs(got_lin - exp) <= 0.006, f"grey {v:.2f}: captured linear {got_lin:.4f} == PBR Neutral {exp:.4f} (no shoulder compression)")

    # --- 4. colour bands (hue accuracy below the threshold)
    col_bad = []
    for i, v in enumerate(COLOR_VALUES):
        cx, cy = COLOR_BANDS[0] + i * BAND_W + 18, COLOR_BANDS[1] + 10
        got = px[cx, cy]
        exp = pbr_byte(v)
        tol = 4 if i >= 7 else 2
        if not bytes_close(got, exp, tol):
            col_bad.append((i, v, tuple(got[:3]), exp))
    ck.check(not col_bad, "9 colour bands match PBR Neutral (hue kept; 0.8 -> 0.76, 0.9 -> ~0.834, (1.0,0.5,0.2) keeps its hue)", str(col_bad[:4]))

    # --- 5. overbright patches: tonemap ordering + bloom halos
    centres = []
    for i in range(6):
        cx, cy = HOT_POS[0] + i * HOT_STEP + 8, HOT_POS[1] + 8
        centres.append(lin(px[cx, cy])[0])
    ck.check(all(centres[i] < centres[i + 1] for i in range(4)) and centres[5] >= centres[4],
             "grey overbright patch centres increase after tonemap (4.0 vs 8.0 may tie at 8-bit): " + " <= ".join(f"{c:.3f}" for c in centres))
    ck.check(centres[4] > 0.97 and centres[5] > 0.98, "4.0 and 8.0 patch centres tonemap close to 1.0", f"{centres[4]:.4f}, {centres[5]:.4f}")
    ck.check(abs(centres[0] - 0.66) <= 0.01, "0.70 patch centre == 0.70 - 0.04 (below the soft knee: no bloom)", f"{centres[0]:.4f}")
    ck.check(centres[5] > 0.99, "8.0 patch centre tonemaps to > 0.99", f"{centres[5]:.4f}")

    halo_right = []
    halo_below = []
    for i in range(6):
        rx = HOT_POS[0] + i * HOT_STEP + HOT_SIZE + 3
        halo_right.append(lin(px[rx, HOT_POS[1] + 8])[0])
        by = HOT_POS[1] + HOT_SIZE + 7
        halo_below.append(lin(px[HOT_POS[0] + i * HOT_STEP + 8, by])[0])
    bg_lin = lin(px[300, 60])[0]
    ck.check(abs(halo_right[0] - bg_lin) <= 0.004, "0.70 patch has no bloom halo 3 px right (== background)", f"{halo_right[0]:.4f} vs bg {bg_lin:.4f}")
    ck.check(all(halo_right[i] < halo_right[i + 1] + 0.002 for i in range(5)) and all(halo_right[i] < halo_right[i + 1] for i in range(1, 5)),
             "bloom halo (+3 px right) grows with patch value 0.95..8.0 (0.70 and 0.95 both ~background): " + " <= ".join(f"{c:.4f}" for c in halo_right))
    ck.check(all(halo_below[i] < halo_below[i + 1] + 0.002 for i in range(5)) and all(halo_below[i] < halo_below[i + 1] for i in range(2, 5)),
             "bloom halo (+7 px below) grows with patch value 1.30..8.0: " + " <= ".join(f"{c:.4f}" for c in halo_below))
    ck.check(halo_right[3] > 0.02, "2.0 patch: halo 3 px right is clearly visible (> 0.02 linear)", f"{halo_right[3]:.4f}")
    ck.check(halo_right[5] > 0.15, "8.0 patch: strong halo 3 px right (> 0.15 linear)", f"{halo_right[5]:.4f}")
    ck.check(halo_below[5] > 0.08, "8.0 patch: halo still visible 7 px below (> 0.08 linear)", f"{halo_below[5]:.4f}")
    ck.check(abs(halo_below[0] - bg_lin) <= 0.002, "0.70 patch has no halo 7 px below (== background)", f"{halo_below[0]:.4f} vs bg {bg_lin:.4f}")

    # coloured hot patches: tonemapped centre + hue-preserving halo
    orange_c = lin(px[184, 188])
    blue_c = lin(px[212, 188])
    orange_h = lin(px[195, 188])
    blue_h = lin(px[223, 188])
    ck.check(orange_c[0] > 0.95 and orange_c[2] < 0.4, "hot orange (3.0,0.6,0.2) centre tonemaps red-dominant", str(tuple(round(c, 3) for c in orange_c)))
    ck.check(blue_c[2] > 0.95 and blue_c[0] < 0.4, "hot blue (0.3,0.6,3.0) centre tonemaps blue-dominant", str(tuple(round(c, 3) for c in blue_c)))
    ck.check(orange_h[0] > 0.03 and orange_h[0] > 2.0 * orange_h[2], "hot orange halo keeps its warm hue (R > 2*B, R > 0.03)", str(tuple(round(c, 4) for c in orange_h)))
    ck.check(blue_h[2] > 0.03 and blue_h[2] > 2.0 * blue_h[0], "hot blue halo keeps its cool hue (B > 2*R, B > 0.03)", str(tuple(round(c, 4) for c in blue_h)))

    # --- 6. small isolated features (top-right)
    small_bad = []
    for (sx, sy, sw, sh, val) in SMALL:
        cx, cy = sx + sw // 2, sy + sh // 2
        got = lin(px[cx, cy])[0]
        exp = pbr_neutral(val)[0]
        if not (exp - 0.006 <= got <= exp + 0.02):
            small_bad.append(((sx, sy, sw, sh), val, round(got, 4), round(exp, 4)))
    ck.check(not small_bad, "small features (2x2 3.0, 1px 4.0/8.0, 3x3 2.0, 6x6 1.5/1.05/1.30/0.70) tonemap as PBR Neutral (+small bloom)", str(small_bad[:3]))
    ck.check(abs(lin(px[340, 20])[0] - 0.66) <= 0.01, "6x6 0.70 feature: centre exactly 0.66 (below the knee, no self-bloom)", f"{lin(px[340, 20])[0]:.4f}")
    ck.check(lin(px[292, 30])[0] > bg_lin + 0.0004, "6x6 1.5 feature has a faint bloom halo 7 px below", f"{lin(px[292, 30])[0]:.4f} vs bg {bg_lin:.4f}")
    ck.check(abs(lin(px[340, 30])[0] - bg_lin) <= 0.002, "6x6 0.70 feature: no halo 7 px below (== background)", f"{lin(px[340, 30])[0]:.4f} vs bg {bg_lin:.4f}")

    # --- 7. black strip stays black (no bloom reaching it, 0.0 tonemaps to 0.0)
    strip_max = max(max(px[x, y][:3]) for y in range(BLACK_STRIP[1], BLACK_STRIP[1] + BLACK_STRIP[3]) for x in range(BLACK_STRIP[0], BLACK_STRIP[0] + BLACK_STRIP[2]))
    ck.check(strip_max <= 1, "black strip (y 250..269) stays black", f"max byte {strip_max}")

    # --- 8. far background clean (no sparse-tap ghosting)
    for (gx, gy) in ((27, 188), (240, 120), (240, 240), (420, 140), (200, 60)):
        l = lin(px[gx, gy])[0]
        ck.check(abs(l - bg_lin) <= 0.004, f"background at ({gx},{gy}) is unchanged by bloom (no ghosting)", f"{l:.4f} vs bg {bg_lin:.4f}")


def analyse_raw(img: Image.Image, ck: Checker, gain: float) -> None:
    px = img.load()
    ck.check(img.size == (W, H), "capture is 480x270", str(img.size))

    def expect(v: float):
        b = to_byte(v * gain)
        return (b, b, b)

    def expect_bg():
        return (to_byte(BG[0] * gain), to_byte(BG[1] * gain), to_byte(BG[2] * gain))

    def got_lin_decoded(pix) -> tuple:
        return tuple(srgb_decode(c / 255.0) / gain for c in pix[:3])

    # HDR values > 1 survive the post pass's screen sampling
    for i, val in enumerate(HOT_VALUES):
        cx, cy = HOT_POS[0] + i * HOT_STEP + 8, HOT_POS[1] + 8
        g = got_lin_decoded(px[cx, cy])
        ok = all(abs(g[c] - val[c]) <= max(0.012, val[c] * 0.02) for c in range(3))
        ck.check(ok, f"HDR value survives screen_texture: patch {i} {val} -> captured {tuple(round(c, 3) for c in g)}", f"bytes {tuple(px[cx, cy][:3])}")
    # explicit proof that the capture is not clipped at 1.0: 2.0/4.0/8.0 encode differently
    b2 = px[100, 188][0]
    b4 = px[128, 188][0]
    b8 = px[156, 188][0]
    e2, e4, e8 = expect(2.0)[0], expect(4.0)[0], expect(8.0)[0]
    ck.check(b2 < b4 < b8, "2.0 / 4.0 / 8.0 encode as three distinct byte levels (not clamped to 1.0): " + f"{b2} < {b4} < {b8}")
    ck.check(abs(b2 - e2) <= 1 and abs(b4 - e4) <= 1 and abs(b8 - e8) <= 1, "linear HDR values 2.0/4.0/8.0 encode at gain-adjusted byte levels", f"bytes {b2},{b4},{b8} vs expected {e2},{e4},{e8}")

    # bands, checker, lines, black are exact linear values
    band_bad = []
    for i, v in enumerate(GREY_VALUES):
        cx, cy = GREY_BANDS[0] + i * BAND_W + 18, GREY_BANDS[1] + 10
        if not bytes_close(px[cx, cy], expect(v), 2):
            band_bad.append((i, v, tuple(px[cx, cy][:3]), expect(v)))
    ck.check(not band_bad, "grey bands hold exact linear values (raw, no tonemap)", str(band_bad[:3]))
    x0, y0, cw, ch = CHECKER_RECT
    bad = 0
    for y in range(y0, y0 + ch):
        for x in range(x0, x0 + cw):
            exp = expect(CHECKER_LIGHT) if ((x - x0) + (y - y0)) % 2 == 0 else expect(CHECKER_DARK)
            if not bytes_close(px[x, y], exp, 2):
                bad += 1
    ck.check(bad == 0, "checkerboard exact in raw capture (nearest sampling, 1-px pixels)", f"{bad} mismatching pixels")
    line_bad = []
    for x in range(10, 24):
        exp = expect(LINE) if x in V_LINES else expect_bg()
        if not bytes_close(px[x, 90], exp, 2):
            line_bad.append((x, tuple(px[x, 90][:3]), exp))
    ck.check(not line_bad, "1-px vertical lines on/off at y=90 are exact in raw capture", str(line_bad[:3]))
    strip_max = max(max(px[x, y][:3]) for y in range(BLACK_STRIP[1], BLACK_STRIP[1] + BLACK_STRIP[3]) for x in range(BLACK_STRIP[0], BLACK_STRIP[0] + BLACK_STRIP[2]))
    ck.check(strip_max == 0, "black strip is exactly 0 in raw capture", f"max byte {strip_max}")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("mode", choices=("final", "raw"))
    ap.add_argument("png")
    ap.add_argument("--gain", type=float, default=0.125, help="gain used for the raw capture (--capture-gain)")
    args = ap.parse_args()

    img = Image.open(args.png).convert("RGB")
    ck = Checker()
    if args.mode == "final":
        analyse_final(img, ck)
    else:
        analyse_raw(img, ck, args.gain)
    print(f"{args.mode} capture {args.png}: {ck.passed} checks passed, {ck.failed} failed")
    return 1 if ck.failed else 0


if __name__ == "__main__":
    sys.exit(main())
