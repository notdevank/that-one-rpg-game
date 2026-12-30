#!/usr/bin/env python3
"""Research pilot: normalise the two new rock packs into the game's R3 look.

Not wired into the game.  Reads the two source packs (kept outside the repo),
re-maps their tones onto the project's own R3 ramps (tools/rock_gen/r3_palettes.py),
adds the R3 1px warm-umber outline ring and the R3 three-step contact shadow band,
and writes proof boards + a few matched sprites under target/rock_previews/.

Run from anywhere:
    python3 tools/rock_import/normalize_pilot.py [--src-dir /path/to/packs]
"""
from __future__ import annotations

import argparse
import json
import sys
from collections import deque
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "rock_gen"))
import r3_palettes as P  # noqa: E402

OUT = ROOT / "target" / "rock_previews" / "import_pilot"
BOARD_DIR = ROOT / "target" / "rock_previews"
SHADOW_RGB = (12, 18, 28)
SHADOW_STEPS = (122, 78, 42)  # inner -> outer, identical to r3_engine.finalize_r3
CONTACT_ROWS = 4
CYAN_RIM = (71, 201, 199)


# ---------------------------------------------------------------------------
# palette helpers
# ---------------------------------------------------------------------------
def lum(c) -> float:
    return 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]


def tones(ramp):
    """Target tones dark -> light (without the outline colour)."""
    if hasattr(ramp, "tones"):
        return list(ramp.tones)
    if hasattr(ramp, "deep"):
        return [ramp.deep, ramp.shadow, ramp.mid, ramp.hi]
    return []


def map_ramp(sorted_src, target_tones):
    """Quantile-map a luminance-sorted source ramp onto the target tones."""
    n, m = len(sorted_src), len(target_tones)
    out = {}
    for i, c in enumerate(sorted_src):
        j = 0 if n == 1 else int(round(i * (m - 1) / (n - 1)))
        out[c] = target_tones[j]
    return out


def outline_of(ramp):
    return ramp.outline


# ---------------------------------------------------------------------------
# geometry helpers
# ---------------------------------------------------------------------------
def nbr4(m):
    p = np.pad(m, 1, constant_values=False)
    return p[:-2, 1:-1] | p[2:, 1:-1] | p[1:-1, :-2] | p[1:-1, 2:]


def finalize_r3_like(art_rgb, solid, outline_rgb, *, bo=CONTACT_ROWS, shadow_span=0.50):
    """Add the R3 outline ring + 3-step contact shadow band.

    art_rgb: HxWx3 uint8 (alpha-ignored, solid mask given); solid: HxW bool.
    Returns RGBA uint8 array of shape (h + 2 + bo, w + 2, 4).
    """
    h, w = solid.shape
    art = np.zeros((h + 2, w + 2, 4), dtype=np.uint8)
    core = np.zeros((h + 2, w + 2), dtype=bool)
    core[1:1 + h, 1:1 + w] = solid
    art[1:1 + h, 1:1 + w, :3] = art_rgb
    art[..., 3] = np.where(core, 255, 0)
    ring = nbr4(core) & ~core
    art[ring, 0], art[ring, 1], art[ring, 2] = outline_rgb
    art[ring, 3] = 255
    allm = core | ring

    h_art, w_art = art.shape[:2]
    low_rows = allm[max(0, h_art - 4):h_art]
    cxs = np.nonzero(low_rows)[1]
    if cxs.size == 0:
        cxs = np.nonzero(allm[h_art - 1])[0]
    fx0, fx1 = float(cxs.min()), float(cxs.max()) + 1.0
    fcx = (fx0 + fx1) * 0.5
    fspan = max(4.0, fx1 - fx0)

    out = np.zeros((h_art + bo, w_art, 4), dtype=np.uint8)
    out[0:h_art] = art
    rx = min(fspan * shadow_span + 1.1, w_art * 0.5 - 0.25)
    ys_s = np.arange(h_art, h_art + bo, dtype=float) + 0.5
    xs_s = np.arange(w_art, dtype=float) + 0.5
    U = (xs_s[None, :] - fcx) / max(rx, 1.0)
    V = (ys_s[:, None] - (h_art - 0.15)) / (bo + 0.55)
    D = U * U + (V * 0.88) ** 2
    alpha = np.zeros_like(D)
    alpha[D <= 0.36] = SHADOW_STEPS[0]
    alpha[(D > 0.36) & (D <= 0.68)] = SHADOW_STEPS[1]
    alpha[(D > 0.68) & (D <= 1.0)] = SHADOW_STEPS[2]
    band = out[h_art:]
    free = band[..., 3] == 0
    a = np.where(free, alpha, 0).astype(np.uint8)
    sm = a > 0
    for k in range(3):
        band[..., k] = np.where(sm, SHADOW_RGB[k], band[..., k])
    band[..., 3] = np.where(sm, a, band[..., 3])
    return out


def cached_lum_map(colors_sorted):
    return list(colors_sorted)


# ---------------------------------------------------------------------------
# Klyssilla (top-down 32x32 tileset) extraction
# ---------------------------------------------------------------------------
def klyss_strip(img, colourway: int, accent: bool):
    """Land arrangement A strip (160x64) for colourway index 0..7."""
    if accent:
        y0 = 128 + 64  # group row 1, bottom half = accent land A
    else:
        y0 = 0         # group row 0, top half = base land A
    return img[y0:y0 + 64, colourway * 160:(colourway + 1) * 160]


def opaque_components(mask, min_px=10):
    H, W = mask.shape
    lab = np.zeros((H, W), np.int32)
    cur = 0
    comps = []
    for y in range(H):
        for x in range(W):
            if mask[y, x] and lab[y, x] == 0:
                cur += 1
                q = deque([(y, x)])
                lab[y, x] = cur
                xs, ys = [], []
                while q:
                    cy, cx = q.popleft()
                    xs.append(cx)
                    ys.append(cy)
                    for dy in (-1, 0, 1):
                        for dx in (-1, 0, 1):
                            ny, nx = cy + dy, cx + dx
                            if 0 <= ny < H and 0 <= nx < W and mask[ny, nx] and lab[ny, nx] == 0:
                                lab[ny, nx] = cur
                                q.append((ny, nx))
                if len(xs) >= min_px:
                    comps.append((min(xs), min(ys), max(xs) - min(xs) + 1, max(ys) - min(ys) + 1, len(xs)))
    return sorted(comps, key=lambda t: -t[4])


def klyss_sprites(img, colourway: int, accent: bool):
    """Crop the main sprites of land arrangement A for one colourway."""
    strip = klyss_strip(img, colourway, accent)
    rgb = strip[..., :3].astype(int)
    cyan = (rgb[..., 2] > rgb[..., 0] + 20) & (rgb[..., 1] > rgb[..., 0] + 20)
    op = (strip[..., 3] == 255) & ~cyan
    comps = opaque_components(op)
    pile = comps[0]
    # 32x31 cluster(s): pick the first 32-wide comp that is not the pile
    cluster = next(c for c in comps if c is not pile and 28 <= c[2] <= 34 and 26 <= c[3] <= 34)
    small = next(c for c in comps if 10 <= c[2] <= 18 and 15 <= c[3] <= 22)
    out = {}
    for name, (x, y, w, h, _) in [("pile", pile), ("cluster", cluster), ("small", small)]:
        region = strip[y:y + h, x:x + w]
        r = region[..., :3].astype(int)
        cy = (r[..., 2] > r[..., 0] + 20) & (r[..., 1] > r[..., 0] + 20)
        solid = (region[..., 3] == 255) & ~cy
        out[name] = (region[..., :3].copy(), solid)
    # pebble scatter: left 32x64 column (all opaque non-cyan pixels there, cropped to bbox)
    reg = strip[0:64, 0:32]
    r = reg[..., :3].astype(int)
    cy = (r[..., 2] > r[..., 0] + 20) & (r[..., 1] > r[..., 0] + 20)
    solid = (reg[..., 3] == 255) & ~cy
    ys, xs = np.nonzero(solid)
    bb = (xs.min(), ys.min(), xs.max() + 1, ys.max() + 1)
    out["pebbles"] = (reg[bb[1]:bb[3], bb[0]:bb[2], :3].copy(), solid[bb[1]:bb[3], bb[0]:bb[2]])
    return out


KL_COLOURWAYS = [
    # (id, display name, group col, accent?, target StoneRamp, biome)
    ("k_imgray", "warm light gray", 0, False, P.MEADOW_MAIN, "EmeraldMeadow"),
    ("k_imdarkgray", "dark warm gray", 1, False, P.MARSH_DARK, "GloamfenMarsh"),
    ("k_rosy", "rosy tan", 2, False, P.AUTUMN_MAIN, "AutumnWoodland"),
    ("k_dkbrown", "dark brown", 3, False, P.AUTUMN_DARK, "AutumnWoodland"),
    ("k_rust", "rust orange", 4, False, P.DESERT_MAIN, "SunbakedDesert"),
    ("k_dkrust", "dark rust", 5, False, P.DESERT_DARK, "SunbakedDesert"),
    ("k_olive", "light olive", 6, False, P.SAVANNA_MAIN, "SunlitSavanna"),
    ("k_dkolive", "dark olive", 7, False, P.MARSH_MAIN, "GloamfenMarsh"),
    ("k_mosslt", "moss green light", 0, True, P.JUNGLE_ALT, "Rainforest"),
    ("k_mossdk", "moss green dark", 1, True, P.JUNGLE_DARK, "Rainforest"),
    ("k_redlt", "terracotta red", 2, True, P.AUTUMN_WARM, "AutumnWoodland"),
    ("k_reddk", "dark red", 3, True, P.DESERT_RED, "SunbakedDesert"),
    ("k_slatelt", "slate blue light", 4, True, P.HIGHLAND_MAIN, "HighlandRock"),
    ("k_slatedk", "slate blue dark", 5, True, P.TAIGA_DARK, "BorealTaiga"),
    ("k_white", "white", 6, True, P.ALPINE_ALT, "SnowyAlpine"),
    ("k_graylt", "light gray", 7, True, P.COASTAL_GRANITE, "Coastal"),
]


def normalise_sprite(region_rgb, solid, tone_map, outline_rgb):
    """tone_map: dict src RGB tuple -> dst RGB tuple. Returns RGBA R3-finalized."""
    h, w = solid.shape
    rgb = region_rgb.copy()
    flat = rgb.reshape(-1, 3)
    out = flat.copy()
    for i in range(len(flat)):
        if not solid.ravel()[i]:
            continue
        c = tuple(int(v) for v in flat[i])
        if c in tone_map:
            out[i] = tone_map[c]
    rgb = out.reshape(h, w, 3)
    # alpha-0 pixels must be fully zero (R3 alpha contract: no hidden colour in the holes)
    rgb = np.where(solid[..., None], rgb, 0).astype(np.uint8)
    return finalize_r3_like(rgb, solid, outline_rgb)


def klyss_tone_map(region_rgb, solid, ramp):
    rgb = region_rgb[solid]
    cols = np.unique(rgb, axis=0)
    cols = sorted([tuple(int(v) for v in c) for c in cols], key=lum)
    return map_ramp(cols, tones(ramp)), outline_of(ramp)


# ---------------------------------------------------------------------------
# Yavuz (isometric 1000-rock pack) extraction
# ---------------------------------------------------------------------------
FEATURE_COLORS = {
    "mossy": ({0x26233c, 0x323146, 0x57566b, 0x8a889b, 0xbcbac4, 0xece8eb, 0xf6eee1},
              {0x1f292a, 0x253c25, 0x3d612f, 0x5f903b, 0x8fbd54, 0xc1dd7a, 0xe3e8ad}),
    "snowy": ({0x242841, 0x323248, 0x57566c, 0x8a889b, 0xbcbac4, 0xece8eb, 0xf6eee1},
              {0x465373, 0x7284a5, 0xa4b4cd, 0xd2dfee, 0xeff4f9, 0xfff7e8, 0xfffdfa}),
    "lava": ({0x100d15, 0x1b1928, 0x2e2c44, 0x565169, 0x89809b, 0xc9b09e},
             {0x150b0f, 0x45110b, 0x6c180d, 0xc53711, 0xff7a1a, 0xffc340, 0xffe3a0, 0xfff0a0}),
    "gold_vein": ({0x19182a, 0x1b1c25, 0x2d3039, 0x474b54, 0x6f7279, 0x9d9fa3, 0xe4dbc9},
                  {0x3f2c23, 0x614218, 0xa5731f, 0xe5a92e, 0xffd862, 0xfff5bc, 0xfff3d0}),
}

YAVUZ_MAP = {
    # sheet stem: (target ramp or gem, feature target or None, biome label)
    "gray": (P.MEADOW_MAIN, None, "Meadow/Coastal"),
    "dark_gray": (P.MARSH_DARK, None, "Marsh/Taiga"),
    "brown": (P.AUTUMN_MAIN, None, "Autumn/Rainforest"),
    "red_rock": (P.DESERT_RED, None, "Desert/Savanna"),
    "sand_beige": (P.DESERT_DARK, None, "Savanna/Desert"),
    "sandstone": (P.DESERT_MAIN, None, "Desert"),
    "limestone": (P.COASTAL_MAIN, None, "Coastal/Savanna"),
    "basalt": (P.BASALT, None, "Highland/Coastal"),
    "lava": (P.BASALT, P.LAVA_GLOW, "Special volcanic"),
    "obsidian": (P.LAVA_CHAR, None, "Special/volcanic"),
    "slate": (P.TAIGA_MAIN, None, "Taiga/Highland"),
    "granite": (P.HIGHLAND_MAIN, None, "Highland/Alpine"),
    "glacier_teal": (P.ALPINE_ALT, None, "SnowyAlpine/Taiga"),
    "ice": (P.CRYSTAL_SAPPHIRE, None, "SnowyAlpine ice"),
    "snowy": (P.ALPINE_MAIN, P.SNOW_CAP, "SnowyAlpine"),
    "marble": (P.COASTAL_MAIN, None, "Ruins/Coastal"),
    "purple": (P.HOST_DARK, None, "Special/Rainforest"),
    "amethyst": (P.CRYSTAL_AMETHYST, None, "Special crystal"),
    "gold_vein": (P.HOST_DARK, P.ORE_GOLD, "Special ore"),
    "mossy": (P.MEADOW_MAIN, P.MOSS_MEADOW, "Meadow/Rainforest"),
}


def yavuz_cell(img_rgba, gy, gx):
    cell = img_rgba[gy * 192:(gy + 1) * 192, gx * 192:(gx + 1) * 192]
    solid = cell[..., 3] == 255
    ys, xs = np.nonzero(solid)
    bb = (xs.min(), ys.min(), xs.max() + 1, ys.max() + 1)
    return cell[bb[1]:bb[3], bb[0]:bb[2], :3].copy(), solid[bb[1]:bb[3], bb[0]:bb[2]]


def hex_to_rgb(h):
    return (h >> 16 & 255, h >> 8 & 255, h & 255)


def yavuz_tone_map(sheet, region_rgb, solid):
    stem = sheet.replace("_isometric.png", "")
    ramp, feat, _ = YAVUZ_MAP[stem]
    rgb = region_rgb[solid]
    cols = np.unique(rgb, axis=0)
    cols = [tuple(int(v) for v in c) for c in cols]
    m = {}
    if feat is not None:
        stone_set, feat_set = FEATURE_COLORS[stem]
        stone_src = [hex_to_rgb(x) for x in stone_set]
        feat_src = [hex_to_rgb(x) for x in feat_set]
        m.update(map_ramp(sorted(stone_src, key=lum), tones(ramp)))
        m.update(map_ramp(sorted(feat_src, key=lum), tones(feat)))
    else:
        m.update(map_ramp(sorted(cols, key=lum), tones(ramp)))
    return m, outline_of(ramp)


def smart_downsample_2x(rgba_like, solid):
    """Darkest-in-block 2x2 downsample (explorer-style), used to show the 50% option."""
    h, w = solid.shape
    h2, w2 = (h + 1) // 2, (w + 1) // 2
    sp = np.zeros((h2 * 2, w2 * 2), bool)
    sp[:h, :w] = solid
    cp = np.zeros((h2 * 2, w2 * 2, 3), np.uint8)
    cp[:h, :w] = rgba_like
    out = np.zeros((h2, w2, 3), np.uint8)
    om = np.zeros((h2, w2), bool)
    for y in range(h2):
        for x in range(w2):
            block = cp[y * 2:y * 2 + 2, x * 2:x * 2 + 2]
            m = sp[y * 2:y * 2 + 2, x * 2:x * 2 + 2]
            if m.any():
                px = block[m]
                dark = min(range(len(px)), key=lambda i: lum(px[i]))
                out[y, x] = px[dark]
                om[y, x] = True
    ys, xs = np.nonzero(om)
    bb = (xs.min(), ys.min(), xs.max() + 1, ys.max() + 1)
    return out[bb[1]:bb[3], bb[0]:bb[2]], om[bb[1]:bb[3], bb[0]:bb[2]]


# ---------------------------------------------------------------------------
# reference R3 sprites for side-by-side rows
# ---------------------------------------------------------------------------
R3_IDS = {
    "EmeraldMeadow": "rock_meadow_boulder_01",
    "SunbakedDesert": "rock_desert_boulder_01",
    "Heath": None,
}


def load_r3():
    import json
    m = json.load(open(ROOT / "assets" / "rocks" / "manifest.json"))
    assets = {a["id"]: a for a in m["assets"]}
    atlas = np.array(Image.open(ROOT / "assets" / "rocks" / "rock_atlas.png").convert("RGBA"))

    def get(rid):
        a = assets[rid]
        return atlas[a["y"]:a["y"] + a["h"], a["x"]:a["x"] + a["w"]].copy()

    return get, assets


# ---------------------------------------------------------------------------
# board helpers
# ---------------------------------------------------------------------------
def get_font(size=13):
    for p in ("/usr/share/fonts/TTF/DejaVuSans.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"):
        if Path(p).exists():
            return ImageFont.truetype(p, size)
    return ImageFont.load_default()


def up(img, s):
    if isinstance(img, np.ndarray):
        img = Image.fromarray(img, "RGBA" if img.shape[-1] == 4 else "RGB")
    return img.resize((img.width * s, img.height * s), Image.NEAREST)


def paste(canvas, img, x, y):
    """alpha-composite a numpy RGBA or PIL RGBA onto canvas at x,y."""
    if isinstance(img, np.ndarray):
        img = Image.fromarray(img, "RGBA")
    canvas.alpha_composite(img, (int(x), int(y)))
    return img.size


def label(draw, x, y, text, fill=(255, 255, 255), font=None):
    draw.text((x, y), text, fill=fill, font=font or get_font(13))


def make_board(path, bg=(26, 28, 34)):
    pass  # boards are built inline below



def wrap_text(draw, text, font, max_w):
    words = text.split(" ")
    lines, cur = [], ""
    for wd in words:
        trial = (cur + " " + wd).strip()
        if draw.textlength(trial, font=font) <= max_w or not cur:
            cur = trial
        else:
            lines.append(cur)
            cur = wd
    if cur:
        lines.append(cur)
    return lines


# ---------------------------------------------------------------------------
# main pilot
# ---------------------------------------------------------------------------
def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--src-dir", default="/home/devank/Downloads")
    args = ap.parse_args()
    src = Path(args.src_dir)
    yav_dir = src / "Rock Rock Rock"
    klyss_file = src / "Rocks by Klyssilla_Tileset_32x32.png"
    OUT.mkdir(parents=True, exist_ok=True)
    BOARD_DIR.mkdir(parents=True, exist_ok=True)
    font = get_font(13)
    font_s = get_font(11)
    font_b = get_font(16)

    # ---------------- Klyssilla: matched sprites for all 16 colourways -------
    klyss = np.array(Image.open(klyss_file).convert("RGBA"))
    kl_matched = {}
    for cid, name, gx, accent, ramp, biome in KL_COLOURWAYS:
        sprites = klyss_sprites(klyss, gx, accent)
        res = {}
        for sname, (rgb, solid) in sprites.items():
            tm, ol = klyss_tone_map(rgb, solid, ramp)
            rgba = normalise_sprite(rgb, solid, tm, ol)
            res[sname] = rgba
            Image.fromarray(rgba, "RGBA").save(OUT / f"{cid}_{sname}.png")
        kl_matched[cid] = res

    # ---------------- Yavuz: matched sprites for 20 types -------------------
    yav_matched = {}
    # one representative cell per type for the map board + pilot sprites
    samples = {k: (2, 0) for k in YAVUZ_MAP}
    samples["gray"] = (0, 0)
    samples["dark_gray"] = (1, 0)
    for stem in YAVUZ_MAP:
        sheet = f"{stem}_isometric.png"
        img = np.array(Image.open(yav_dir / sheet).convert("RGBA"))
        gy, gx = samples[stem]
        rgb, solid = yavuz_cell(img, gy, gx)
        tm, ol = yavuz_tone_map(sheet, rgb, solid)
        rgba = normalise_sprite(rgb, solid, tm, ol)
        yav_matched[stem] = rgba
        Image.fromarray(rgba, "RGBA").save(OUT / f"yavuz_{stem}.png")

    # ---------------- Board 1: Klyssilla colourway map (orig vs matched) ----
    cell_w, cell_h = 360, 190
    cols_n = 4
    rows_n = 4
    W = cols_n * cell_w + 20
    H = 70 + rows_n * cell_h
    board = Image.new("RGBA", (W, H), (26, 28, 34, 255))
    d = ImageDraw.Draw(board)
    label(d, 14, 10, "Klyssilla 32x32 top-down pack -> game look (R3 ramp, warm-umber outline, 3-step contact shadow)", (255, 255, 255), font_b)
    label(d, 14, 36, "Left: original big pile (land A). Right: normalised to the R3 biome ramp. White text = colourway -> target ramp / biome.", (190, 200, 210), font_s)
    for i, (cid, name, gx, accent, ramp, biome) in enumerate(KL_COLOURWAYS):
        cx = 10 + (i % cols_n) * cell_w
        cy = 70 + (i // cols_n) * cell_h
        # biome ground card
        ground = P.BIOME_KITS[biome].ground
        d.rectangle([cx, cy, cx + cell_w - 12, cy + cell_h - 10], fill=tuple(ground) + (255,))
        sprites = klyss_sprites(klyss, gx, accent)
        orig_rgb, orig_solid = sprites["pile"]
        orig = np.zeros(orig_rgb.shape[:2] + (4,), np.uint8)
        orig[..., :3] = orig_rgb
        orig[..., 3] = np.where(orig_solid, 255, 0)
        norm = kl_matched[cid]["pile"]
        paste(board, up(orig, 2), cx + 8, cy + 30)
        paste(board, up(norm, 2), cx + 132, cy + 30)
        label(d, cx + 8, cy + 6, f"{name}", (20, 20, 20), font)
        label(d, cx + 8, cy + cell_h - 26, f"-> {[k for k,v in vars(P).items() if v is ramp][0]} · {biome}", (20, 20, 20), font_s)
    board.convert("RGB").save(BOARD_DIR / "rocks_klyssilla_colourway_map.png")

    # ---------------- Board 2: Yavuz type map (20 types) --------------------
    cell_w, cell_h = 340, 200
    cols_n, rows_n = 4, 5
    W = cols_n * cell_w + 20
    H = 74 + rows_n * cell_h
    board = Image.new("RGBA", (W, H), (26, 28, 34, 255))
    d = ImageDraw.Draw(board)
    label(d, 14, 10, "Yavuz CC0 isometric pack: 20 material types -> target R3 ramp / biome", (255, 255, 255), font_b)
    label(d, 14, 38, "Sample cell shown in original colour. Every sheet = 50 unique rocks (10x5 cells of 192x192, 32px tile grid) = 1000 rocks.", (190, 200, 210), font_s)
    for i, (stem, (ramp, feat, biome)) in enumerate(YAVUZ_MAP.items()):
        cx = 10 + (i % cols_n) * cell_w
        cy = 74 + (i // cols_n) * cell_h
        d.rectangle([cx, cy, cx + cell_w - 12, cy + cell_h - 10], fill=(44, 48, 58, 255))
        sheet = f"{stem}_isometric.png"
        img = np.array(Image.open(yav_dir / sheet).convert("RGBA"))
        gy, gx = samples[stem]
        rgb, solid = yavuz_cell(img, gy, gx)
        orig = np.zeros(rgb.shape[:2] + (4,), np.uint8)
        orig[..., :3] = rgb
        orig[..., 3] = np.where(solid, 255, 0)
        img_pil = up(Image.fromarray(orig, "RGBA"), 1)
        hh = img_pil.height
        paste(board, img_pil, cx + 8, cy + 28 + max(0, (cell_h - 60 - hh) // 2))
        ramp_name = [k for k, v in vars(P).items() if v is ramp][0]
        label(d, cx + 8, cy + 6, stem.replace("_", " "), (20, 20, 20), font_b)
        label(d, cx + 8, cy + cell_h - 44, f"-> {ramp_name}", (20, 20, 20), font_s)
        label(d, cx + 8, cy + cell_h - 28, biome, (20, 20, 20), font_s)
    board.convert("RGB").save(BOARD_DIR / "rocks_yavuz_type_map.png")

    # ---------------- Board 3: Yavuz archetype rows (gray sheet) -----------
    gray = np.array(Image.open(yav_dir / "gray_isometric.png").convert("RGBA"))
    row_labels = [
        "row 0 - single small rocks (pebble/small)",
        "row 1 - single medium rocks (boulder)",
        "row 2 - clusters / piles (outcrop)",
        "row 3 - formations: standing stones, cairns, dolmens, column rows (spire/giant)",
        "row 4 - large formations: arches, spires, tables, boulder groups (giant)",
    ]
    bg = Image.new("RGBA", (1920 + 300, 960), (26, 28, 34, 255))
    ground = Image.new("RGBA", (1920, 960), (84, 122, 80, 255))
    ground.alpha_composite(Image.fromarray(gray, "RGBA"))
    bg.alpha_composite(ground, (300, 0))
    d = ImageDraw.Draw(bg)
    for r in range(5):
        y = r * 192 + 8
        for line in wrap_text(d, row_labels[r], font, 284):
            label(d, 8, y, line, (255, 255, 255), font)
            y += 18
        for c in range(10):
            label(d, 300 + c * 192 + 6, r * 192 + 4, f"r{r}c{c}", (255, 255, 255), font_s)
    bg.convert("RGB").save(BOARD_DIR / "rocks_yavuz_archetype_rows.png")

    # ---------------- Board 4: Klyssilla style match (3x) -------------------
    r3_get, r3_assets = load_r3()
    rows_kl = [
        ("k_imgray", "EmeraldMeadow", ["rock_meadow_boulder_01", "rock_meadow_small_01"]),
        ("k_mosslt", "Rainforest", ["rock_rainforest_boulder_vine", "rock_rainforest_small_mossy"]),
        ("k_rust", "SunbakedDesert", ["rock_desert_boulder_01", "rock_desert_small_01"]),
        ("k_white", "SnowyAlpine", ["rock_alpine_boulder_snowcap", "rock_alpine_small_snowcap"]),
    ]
    S = 3
    row_h = 236
    W = 1180
    H = 70 + len(rows_kl) * row_h
    board = Image.new("RGBA", (W, H), (26, 28, 34, 255))
    d = ImageDraw.Draw(board)
    label(d, 14, 10, "Klyssilla -> game look, 3x: original | matched to R3 biome ramp + umber outline + 3-step contact shadow | R3 native", (255, 255, 255), font_b)
    label(d, 14, 38, "Row ground = the biome's R3 preview ground (r3_palettes.BIOME_KITS). Matched sprites keep the source's 1:1 pixel scale.", (190, 200, 210), font_s)
    for ri, (cid, biome, r3ids) in enumerate(rows_kl):
        cy = 70 + ri * row_h
        gcol = P.BIOME_KITS[biome].ground
        d.rectangle([10, cy, W - 10, cy + row_h - 12], fill=tuple(gcol) + (255,))
        name = next(x[1] for x in KL_COLOURWAYS if x[0] == cid)
        label(d, 20, cy + 6, f"{biome}  ·  Klyssilla colourway: {name}", (18, 18, 18), font)
        x = 20
        gx, accent = next((x[2], x[3]) for x in KL_COLOURWAYS if x[0] == cid)
        sprites = klyss_sprites(klyss, gx, accent)
        rgb, solid = sprites["pile"]
        orig = np.zeros(rgb.shape[:2] + (4,), np.uint8)
        orig[..., :3] = rgb
        orig[..., 3] = np.where(solid, 255, 0)
        x += paste(board, up(orig, S), x, cy + 34)[0] + 6
        rgb, solid = sprites["cluster"]
        orig = np.zeros(rgb.shape[:2] + (4,), np.uint8)
        orig[..., :3] = rgb
        orig[..., 3] = np.where(solid, 255, 0)
        x += paste(board, up(orig, S), x, cy + 50)[0] + 20
        x += paste(board, up(kl_matched[cid]["pile"], S), x, cy + 34)[0] + 6
        x += paste(board, up(kl_matched[cid]["cluster"], S), x, cy + 50)[0] + 20
        for rid in r3ids:
            x += paste(board, up(r3_get(rid), S), x, cy + 40)[0] + 6
    board.convert("RGB").save(BOARD_DIR / "rocks_style_match_klyssilla_3x.png")

    # ---------------- Board 5: Yavuz style match (2x) ------------------------
    rows_yav = [
        ("gray", 0, 0, "EmeraldMeadow", "rock_meadow_boulder_01"),
        ("mossy", 2, 0, "EmeraldMeadow", "rock_meadow_boulder_mossy"),
        ("sandstone", 2, 0, "SunbakedDesert", "rock_desert_shelf_slab"),
        ("snowy", 2, 0, "SnowyAlpine", "rock_alpine_outcrop_snow_shelf"),
        ("granite", 4, 2, "HighlandRock", "rock_highland_giant_split"),
        ("lava", 2, 0, "Special", "landmark_lava_boulder"),
        ("gold_vein", 2, 0, "Special", "ore_gold_outcrop"),
        ("marble", 0, 0, "Coastal", "rock_coastal_boulder_01"),
    ]
    S = 2
    row_h = 350
    W = 1320
    H = 70 + len(rows_yav) * row_h
    board = Image.new("RGBA", (W, H), (26, 28, 34, 255))
    d = ImageDraw.Draw(board)
    label(d, 14, 10, "Yavuz CC0 pack -> game look, 2x: original | matched 1:1 | matched at 50% smart 2x2 | R3 native", (255, 255, 255), font_b)
    label(d, 14, 38, "Original keeps the baked right-hand cast shadow; matched drops it and adds the R3 1px umber ring + 3-step contact band.", (190, 200, 210), font_s)
    for ri, (stem, gy, gx, biome, rid) in enumerate(rows_yav):
        cy = 70 + ri * row_h
        gcol = P.BIOME_KITS[biome].ground
        d.rectangle([10, cy, W - 10, cy + row_h - 12], fill=tuple(gcol) + (255,))
        label(d, 20, cy + 6, f"{stem.replace('_', ' ')}  r{gy}c{gx}  ->  {biome}   (R3 native: {rid})", (18, 18, 18), font)
        sheet = f"{stem}_isometric.png"
        img = np.array(Image.open(yav_dir / sheet).convert("RGBA"))
        cellimg = img[gy * 192:(gy + 1) * 192, gx * 192:(gx + 1) * 192]
        x = 20
        # original (with baked shadow, as shipped)
        oys, oxs = np.nonzero(cellimg[..., 3] > 0)
        obb = (oxs.min(), oys.min(), oxs.max() + 1, oys.max() + 1)
        orig_full = cellimg[obb[1]:obb[3], obb[0]:obb[2]]
        x += paste(board, up(orig_full, S), x, cy + 30)[0] + 14
        # matched 1:1
        rgb, solid = yavuz_cell(img, gy, gx)
        tm, ol = yavuz_tone_map(sheet, rgb, solid)
        matched = normalise_sprite(rgb, solid, tm, ol)
        x += paste(board, up(matched, S), x, cy + 30)[0] + 14
        # 50% smart downsample
        msolid = matched[..., 3] == 255
        half_rgb, half_solid = smart_downsample_2x(matched[..., :3], msolid)
        ramp, _, _ = YAVUZ_MAP[stem]
        half = finalize_r3_like(half_rgb, half_solid, outline_of(ramp))
        x += paste(board, up(half, S), x, cy + 30)[0] + 14
        # R3 native
        r3img = r3_get(rid)
        if max(r3img.shape[0], r3img.shape[1]) > 130:
            r3s = 1
        else:
            r3s = 2
        x += paste(board, up(r3img, r3s), x, cy + 40)[0] + 6
    board.convert("RGB").save(BOARD_DIR / "rocks_style_match_yavuz_2x.png")

    # ---------------- QA summary --------------------------------------------
    report = {"klyssilla": {}, "yavuz": {}}
    problems = []

    def check(rgba, allowed, label_):
        al = np.unique(rgba[..., 3])
        ok_alpha = set(int(v) for v in al) <= {0, 255, 42, 78, 122}
        rgb = rgba[rgba[..., 3] == 255][:, :3]
        cols = set(tuple(int(v) for v in c) for c in np.unique(rgb, axis=0))
        ok_col = cols <= set(allowed)
        soft = (rgba[..., 3] > 0) & (rgba[..., 3] < 255)
        ok_soft = bool((rgba[soft][:, :3] == np.array(SHADOW_RGB)).all()) if soft.any() else True
        if not (ok_alpha and ok_col and ok_soft):
            problems.append((label_, ok_alpha, ok_col, ok_soft, sorted(cols - set(allowed))[:5]))
        return {"w": int(rgba.shape[1]), "h": int(rgba.shape[0]), "base_offset_y": CONTACT_ROWS,
                "colors": len(cols), "alpha": sorted(int(v) for v in al), "ok": ok_alpha and ok_col and ok_soft}

    for cid, name, gx, accent, ramp, biome in KL_COLOURWAYS:
        allowed = list(ramp.tones) + [ramp.outline]
        report["klyssilla"][cid] = {sn: check(kl_matched[cid][sn], allowed, f"{cid}_{sn}") for sn in kl_matched[cid]}
    for stem, (ramp, feat, biome) in YAVUZ_MAP.items():
        allowed = list(tones(ramp)) + [outline_of(ramp)]
        if feat is not None:
            allowed += list(tones(feat))
        report["yavuz"][stem] = check(yav_matched[stem], allowed, f"yavuz_{stem}")
    report["problems"] = problems
    (OUT / "pilot_report.json").write_text(json.dumps(report, indent=1))
    print("QA problems:", len(problems), problems[:5])
    print("boards + pilot sprites written to", BOARD_DIR, OUT)


if __name__ == "__main__":
    main()
