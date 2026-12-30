#!/usr/bin/env python3
"""V6 hero flora library builder — 195 original, project-owned pixel-art sprites.

V6 redesigns the flora for bigger in-game trees:
- Trees are authored natively at hero size (no runtime upscaling): graded classes
  sapling ~72, small ~110, medium ~142, tall ~172, giant ~204 px tall.
- Finer leaf detail: smaller 5-8 px leaf clusters, more of them, smaller rim nibs,
  denser conifer needle shelves / feather-palm leaflets, slimmer trunks with bark
  plates kept at constant density.
- Bushes and other foliage keep their V5 footprints/sizes but are redrawn with the
  same finer leaf language.

Reads the frozen V5 ID registry (tools/flora_gen/v5_registry.json) and V5 sizes
(tools/flora_gen/v5_sizes.json), synthesizes V6 art through v6_engine / v6_trees /
v6_flora / v6_leaves, packs the atlas, verifies through headless photocraft-cli,
runs the QA gate and writes manifest.json + src/terrain/flora_data.rs + previews.
"""

from __future__ import annotations

import json
import random
import sys
import time
from pathlib import Path
from typing import Any

from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parent))

from artcraft_cli import photocraft_run
from build_library_v5 import build_v5_specs
import v6_flora
import v6_trees

REPO_ROOT = Path(__file__).resolve().parents[2]
ASSETS_DIR = REPO_ROOT / "assets" / "flora"
PREVIEWS_DIR = REPO_ROOT / "target" / "flora_previews"
RUST_DATA_PATH = REPO_ROOT / "src" / "terrain" / "flora_data.rs"
V5_SNAPSHOT = PREVIEWS_DIR / "v5_snapshot"
V5_SIZES_PATH = Path(__file__).resolve().parent / "v5_sizes.json"

# Native hero sizes (sprite height incl. shadow rows). The smooth-terrain runtime no longer
# upscales trees, so these are the final on-screen pixel heights.
V6_TARGET_H = {"sapling": 72, "small": 110, "medium": 142, "tall": 172, "giant": 204}

TREE_MAX_W = 272  # keep hero canopies from swallowing the 480x270 view (wide acacias)


def v6_fn(name: str):
    for mod in (v6_trees, v6_flora):
        if hasattr(mod, name):
            return getattr(mod, name)
    raise KeyError(name)


def scale_tree_args(args: list, params: dict, f: float) -> tuple[list, dict]:
    """Scale a tree spec's (w, h) by `f`, preserving the species aspect ratio."""
    args = list(args)
    params = dict(params)
    if len(args) >= 2:
        args[0] = max(8, round(args[0] * f))
        args[1] = max(8, round(args[1] * f))
    else:
        if "w" in params:
            params["w"] = max(8, round(params["w"] * f))
        if "h" in params:
            params["h"] = max(8, round(params["h"] * f))
    return args, params


def build_v6_specs() -> list[dict[str, Any]]:
    v5_sizes = json.loads(V5_SIZES_PATH.read_text(encoding="utf-8"))
    out: list[dict[str, Any]] = []
    for spec in build_v5_specs():
        s = dict(spec)
        s["fn"] = v6_fn(s["fn"].__name__)
        if s["category"] == "trees":
            th = V6_TARGET_H[s["height_class"]]
            w0, h0 = v5_sizes[s["id"]]
            f = th / h0
            if w0 * f > TREE_MAX_W:
                f = TREE_MAX_W / w0
            s["args"], s["params"] = scale_tree_args(s["args"], s["params"], f)
            s["target_h"] = th
        out.append(s)
    assert len(out) == 195, len(out)
    return out


# ---------------------------------------------------------------------------
# QA
# ---------------------------------------------------------------------------
def qa_sprite(im: Image.Image, meta: dict[str, Any], category: str) -> list[str]:
    errs: list[str] = []
    w, h = im.size
    if category == "trees":
        if not (50 <= w <= 290 and 64 <= h <= 232):
            errs.append(f"tree size {w}x{h} out of range")
    else:
        if not (18 <= w <= 56 and 16 <= h <= 80):
            errs.append(f"flora size {w}x{h} out of range")
    arr = im.convert("RGBA").tobytes()
    opaque = soft = bad = 0
    for i in range(0, len(arr), 4):
        a = arr[i + 3]
        if a == 255:
            opaque += 1
        elif a > 0:
            soft += 1
            if (arr[i], arr[i + 1], arr[i + 2]) != (12, 18, 28):
                bad += 1
    if opaque < 80:
        errs.append(f"too few opaque pixels ({opaque})")
    if soft == 0:
        errs.append("missing soft shadow")
    if bad > 0:
        errs.append(f"{bad} halo pixels")
    bo = meta["base_offset_y"]
    if bo < 2:
        errs.append(f"base_offset_y {bo} < 2")
    if not any(arr[(h - bo - 1) * w * 4 + x * 4 + 3] == 255 for x in range(w)):
        errs.append("empty contact row")
    # no opaque art clipped flat by the sprite box: finish() keeps a transparent 1 px border
    def op_at(x: int, y: int) -> bool:
        return arr[(y * w + x) * 4 + 3] == 255
    if (
        any(op_at(x, 0) for x in range(w))
        or any(op_at(x, h - 1) for x in range(w))
        or any(op_at(0, y) for y in range(h))
        or any(op_at(w - 1, y) for y in range(h))
    ):
        errs.append("opaque art clipped at sprite edge")
    if category == "trees":
        # no tiny detached foliage specks floating above the ground dressing
        seen = [[False] * w for _ in range(h)]
        comps: list[list[tuple[int, int]]] = []
        for y0 in range(h):
            for x0 in range(w):
                if not op_at(x0, y0) or seen[y0][x0]:
                    continue
                stack = [(y0, x0)]
                seen[y0][x0] = True
                pts: list[tuple[int, int]] = []
                while stack:
                    cy, cx = stack.pop()
                    pts.append((cy, cx))
                    for dy in (-1, 0, 1):
                        for dx in (-1, 0, 1):
                            qy, qx = cy + dy, cx + dx
                            if 0 <= qy < h and 0 <= qx < w and op_at(qx, qy) and not seen[qy][qx]:
                                seen[qy][qx] = True
                                stack.append((qy, qx))
                comps.append(pts)
        base_row = h - bo - 1
        comps.sort(key=len, reverse=True)
        for pts in comps[1:]:
            if len(pts) <= 260 and max(p_[0] for p_ in pts) <= base_row - 8:
                errs.append(f"detached {len(pts)} px foliage speck above the ground")
                break
    for y in range(h - bo, h):
        for x in range(w):
            a = arr[(y * w + x) * 4 + 3]
            if a == 255:
                errs.append("opaque art below base line")
                break
    return errs


def main() -> int:
    t0 = time.time()
    specs = build_v6_specs()
    trees_n = sum(1 for s in specs if s["category"] == "trees")
    flora_n = len(specs) - trees_n
    print(f"Building V6 hero pixel-art library: {len(specs)} assets ({trees_n} trees, {flora_n} flora)")

    entries: list[dict[str, Any]] = []
    errors: list[str] = []
    fit_misses: list[tuple[str, int, int]] = []
    seen_buffers: dict[bytes, str] = {}
    for idx, s in enumerate(specs, 1):
        args, params = list(s["args"]), dict(s["params"])
        rng = random.Random(s["seed"])
        im, meta = s["fn"](rng, *args, **params)
        # 2-pass fitting: land tree heights on the class target (fixed canvas margins make the
        # first linear estimate a few percent off for some species).
        if "target_h" in s:
            th = s["target_h"]
            for _ in range(4):
                if abs(meta["height"] - th) <= max(1.5, 0.015 * th):
                    break
                a2, p2 = scale_tree_args(args, params, th / meta["height"])
                if a2 == args and p2 == params:
                    break
                rng2 = random.Random(s["seed"])
                im2, meta2 = s["fn"](rng2, *a2, **p2)
                if abs(meta2["height"] - th) >= abs(meta["height"] - th):
                    break
                args, params, im, meta = a2, p2, im2, meta2
        if "target_h" in s and abs(meta["height"] - s["target_h"]) > max(1.5, 0.015 * s["target_h"]):
            fit_misses.append((s["id"], meta["height"], s["target_h"]))
        aid, cat, bm = s["id"], s["category"], s["biome"]
        sub = ASSETS_DIR / "trees" / bm.lower() if cat == "trees" else ASSETS_DIR / cat
        sub.mkdir(parents=True, exist_ok=True)
        dst = sub / f"{aid}.png"
        im.save(dst, format="PNG")
        im2 = Image.open(dst).convert("RGBA")
        errs = qa_sprite(im2, meta, cat)
        raw = im2.tobytes()
        if raw in seen_buffers:
            errs.append(f"duplicate buffer of {seen_buffers[raw]}")
        seen_buffers[raw] = aid
        for e in errs:
            errors.append(f"{aid}: {e}")
        entries.append({
            "id": aid,
            "path": dst.relative_to(REPO_ROOT).as_posix(),
            "category": cat,
            "biome": bm,
            "prop_kind": s["prop_kind"],
            "species": s["species"],
            "height_class": s["height_class"],
            "tags": list(s["tags"]),
            "width": meta["width"],
            "height": meta["height"],
            "base_offset_y": meta["base_offset_y"],
            "colors": meta["colors"],
            "source": {
                "kind": "project_owned_v6_hero_pixel_engine",
                "tools": ["v6_engine.py", "v6_trees.py", "v6_flora.py", "v6_leaves.py", "photocraft-cli 0.24.6"],
                "license": "project-owned",
            },
            "technical_checks_passed": not errs,
        })
        if idx % 25 == 0 or idx == len(specs):
            print(f"  synthesized {idx}/{len(specs)} ({time.time() - t0:.1f}s)")

    # ---- shelf-pack atlas (2px pad, 4096 max width, dims multiple of 4) ----
    pad = 2
    sorted_e = sorted(entries, key=lambda e: (-e["height"], e["id"]))
    max_w = 4096
    x, y, row_h, used_w = pad, pad, 0, 0
    placements: dict[str, tuple[int, int]] = {}
    for e in sorted_e:
        w, h = e["width"], e["height"]
        if x + w + pad > max_w:
            x = pad
            y += row_h + pad
            row_h = 0
        placements[e["id"]] = (x, y)
        x += w + pad
        used_w = max(used_w, x)
        row_h = max(row_h, h)
    aw = ((used_w + 3) // 4) * 4
    ah = ((y + row_h + pad + 3) // 4) * 4
    atlas = Image.new("RGBA", (aw, ah), (0, 0, 0, 0))
    for e in entries:
        px, py = placements[e["id"]]
        e["atlas_x"], e["atlas_y"] = px, py
        atlas.alpha_composite(Image.open(REPO_ROOT / e["path"]).convert("RGBA"), (px, py))

    atlas_tmp = ASSETS_DIR / "flora_atlas_raw_v6.png"
    atlas_path = ASSETS_DIR / "flora_atlas.png"
    atlas.save(atlas_tmp, format="PNG")
    # lossless verification through the project's headless PhotoCraft CLI (no-op grade keeps pixels identical)
    photocraft_run(atlas_tmp, atlas_path, [("image.adjustments.hueSaturation", {"saturation": 0})], fs_root=ASSETS_DIR)
    atlas_tmp.unlink(missing_ok=True)
    png_back = Image.open(atlas_path).convert("RGBA")
    if png_back.size != (aw, ah):
        errors.append(f"atlas size drift {png_back.size} vs {(aw, ah)}")
    ref_atlas = Image.new("RGBA", (aw, ah), (0, 0, 0, 0))
    for e in entries:
        ref_atlas.alpha_composite(Image.open(REPO_ROOT / e["path"]).convert("RGBA"), (e["atlas_x"], e["atlas_y"]))
    if png_back.tobytes() != ref_atlas.tobytes():
        errors.append("atlas pixels differ from individual sprites after photocraft pass")
    if aw % 4 or ah % 4:
        errors.append(f"atlas dims not multiple of 4: {aw}x{ah}")
    print(f"Packed atlas: {aw}x{ah}, {atlas_path.stat().st_size // 1024} KB")
    if fit_misses:
        worst = max(abs(h - t) for _, h, t in fit_misses)
        print(f"Height fit: {trees_n - len(fit_misses)}/{trees_n} within 1.5% tolerance; "
              f"{len(fit_misses)} outside (worst {worst} px): " + ", ".join(f"{i}:{h}/{t}" for i, h, t in fit_misses[:8]))

    if errors:
        print(f"QA ERRORS ({len(errors)}):")
        for er in errors[:60]:
            print("  -", er)
    else:
        print(f"QA PASSED: {len(entries)}/{len(entries)} V6 sprites clean (zero halos, valid anchors & contact rows, unique buffers, "
              f"size bounds, atlas parity)")

    manifest = {
        "schema_version": 6,
        "generated_by": "tools/flora_gen/build_library_v6.py",
        "artcraft_tools": ["v6_engine.py", "v6_trees.py", "v6_flora.py", "v6_leaves.py", "photocraft-cli 0.24.6"],
        "atlas": {"path": "assets/flora/flora_atlas.png", "width": aw, "height": ah},
        "counts": {"total": len(entries), "trees": trees_n, "flora_and_bushes": flora_n},
        "assets": sorted(entries, key=lambda x: x["id"]),
    }
    (ASSETS_DIR / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")

    lines = [
        "// @generated by tools/flora_gen/build_library_v6.py — do not edit by hand.",
        "// V6 hero original project-owned pixel-art flora: native hero-size trees (no runtime upscale),",
        "// finer leaf clusters + visible limbs, finer foliage at V5 sizes + photocraft-cli lossless pass.",
        "",
        'pub const FLORA_ATLAS_PNG: &[u8] = include_bytes!("../../assets/flora/flora_atlas.png");',
        f"#[allow(dead_code)] pub const FLORA_ATLAS_W: u32 = {aw};",
        f"#[allow(dead_code)] pub const FLORA_ATLAS_H: u32 = {ah};",
        "",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct FloraMeta {",
        "    pub id: &'static str,",
        "    pub category: &'static str,",
        "    pub biome: &'static str,",
        "    pub prop_kind: &'static str,",
        "    pub height_class: &'static str,",
        "    pub x: u32,",
        "    pub y: u32,",
        "    pub w: u32,",
        "    pub h: u32,",
        "    pub base_offset_y: u32,",
        "}",
        "",
        "pub const FLORA_ENTRIES: &[FloraMeta] = &[",
    ]
    for e in sorted(entries, key=lambda x: (x["category"], x["biome"], x["prop_kind"], x["id"])):
        lines.append(
            f'    FloraMeta {{ id: "{e["id"]}", category: "{e["category"]}", biome: "{e["biome"]}", '
            f'prop_kind: "{e["prop_kind"]}", height_class: "{e["height_class"]}", '
            f'x: {e["atlas_x"]}, y: {e["atlas_y"]}, w: {e["width"]}, h: {e["height"]}, '
            f'base_offset_y: {e["base_offset_y"]} }},'
        )
    lines.extend(["];", ""])
    RUST_DATA_PATH.write_text("\n".join(lines), encoding="utf-8")

    write_previews(entries)
    print(f"Done in {time.time() - t0:.1f}s.")
    return 1 if errors else 0


# ---------------------------------------------------------------------------
# preview sheets (V6)
# ---------------------------------------------------------------------------
BG_MAP = {
    "EmeraldMeadow": (72, 112, 74, 255),
    "AutumnWoodland": (118, 84, 58, 255),
    "BorealTaiga": (54, 92, 80, 255),
    "SnowyAlpine": (190, 208, 230, 255),
    "GloamfenMarsh": (58, 84, 70, 255),
    "SunlitSavanna": (176, 140, 66, 255),
    "SunbakedDesert": (208, 172, 116, 255),
    "Rainforest": (40, 92, 66, 255),
    "HighlandRock": (128, 130, 132, 255),
    "Coastal": (212, 190, 138, 255),
}


def _label(dr: ImageDraw.ImageDraw, xy: tuple[int, int], text: str, fill=(250, 250, 242, 255)) -> None:
    x, y = xy
    dr.text((x + 1, y + 1), text, fill=(20, 22, 20, 255))
    dr.text((x, y), text, fill=fill)


def _open_entry(e: dict[str, Any]) -> Image.Image:
    return Image.open(REPO_ROOT / e["path"]).convert("RGBA")


def write_previews(entries: list[dict[str, Any]]) -> None:
    PREVIEWS_DIR.mkdir(parents=True, exist_ok=True)
    by_id = {e["id"]: e for e in entries}
    order = ["EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh", "SunlitSavanna",
             "SunbakedDesert", "Rainforest", "HighlandRock", "Coastal"]

    # ---------- all 116 hero trees, 1x, 10 biome rows ----------
    tree_entries = [e for e in entries if e["category"] == "trees"]
    cols = 12
    cw = max(e["width"] for e in tree_entries) + 10
    ch = max(e["height"] for e in tree_entries) + 26
    sheet = Image.new("RGBA", (cols * cw, len(order) * ch), (33, 40, 36, 255))
    dr = ImageDraw.Draw(sheet)
    for r, bm in enumerate(order):
        dr.rectangle([0, r * ch, cols * cw, (r + 1) * ch - 1], fill=BG_MAP[bm])
        row_items = sorted([e for e in entries if e["category"] == "trees" and e["biome"] == bm], key=lambda e: (e["height"], e["id"]))
        _label(dr, (8, r * ch + 4), f"{bm} ({len(row_items)} hero trees, V6 native-resolution)", (250, 250, 244, 255))
        for c, e in enumerate(row_items[:cols]):
            im = _open_entry(e)
            sheet.alpha_composite(im, (c * cw + (cw - im.width) // 2, r * ch + ch - 22 - im.height))
            _label(dr, (c * cw + 4, r * ch + ch - 17), f"{e['species'][:12]} {e['height_class'][:3]} {e['width']}x{e['height']}", (246, 246, 238, 255))
    sheet.save(PREVIEWS_DIR / "v6_all_trees_116_1x.png")

    # ---------- all 79 flora & bushes, 2x (same sizes as V5) ----------
    flora = sorted([e for e in entries if e["category"] != "trees"], key=lambda e: (e["category"], e["biome"], e["id"]))
    fcols = 8
    max_flora_w = max(e["width"] for e in flora)
    max_flora_h = max(e["height"] for e in flora)
    fcw = max(92, max_flora_w + 10)
    fch = max(62, max_flora_h + 18)
    frows = (len(flora) + fcols - 1) // fcols
    fsheet = Image.new("RGBA", (fcols * fcw, frows * fch), (58, 98, 66, 255))
    fdr = ImageDraw.Draw(fsheet)
    for i, e in enumerate(flora):
        r, c = divmod(i, fcols)
        fdr.rectangle([c * fcw, r * fch, (c + 1) * fcw - 1, (r + 1) * fch - 1], fill=BG_MAP[e["biome"]])
        im = _open_entry(e)
        fsheet.alpha_composite(im, (c * fcw + (fcw - im.width) // 2, r * fch + fch - 12 - im.height))
        _label(fdr, (c * fcw + 3, r * fch + fch - 11), e["id"].split("_", 1)[1].replace("_", " ")[:15], (248, 248, 240, 255))
    fsheet.resize((fsheet.width * 2, fsheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS_DIR / "v6_all_flora_79_2x.png")

    # ---------- showcase close-ups, 2x ----------
    showcase = ["meadow_oak_giant", "meadow_oak_tall", "taiga_spruce_tall", "taiga_fir_giant",
                "savanna_acacia_tall", "desert_palm_tall", "marsh_willow_giant", "jungle_kapok_giant",
                "autumn_maple_giant", "highland_dead_lightning", "meadow_birch_tall", "marsh_mangrove_mid"]
    scw = max(by_id[aid]["width"] for aid in showcase) + 48
    sch = max(by_id[aid]["height"] for aid in showcase) + 40
    rows = (len(showcase) + 3) // 4
    ssheet = Image.new("RGBA", (4 * scw, rows * sch), BG_MAP["EmeraldMeadow"])
    sdr = ImageDraw.Draw(ssheet)
    for i, aid in enumerate(showcase):
        r, c = divmod(i, 4)
        e = by_id[aid]
        sdr.rectangle([c * scw, r * sch, (c + 1) * scw - 1, (r + 1) * sch - 1], fill=BG_MAP[e["biome"]])
        im = _open_entry(e)
        ssheet.alpha_composite(im, (c * scw + (scw - im.width) // 2, (r + 1) * sch - 34 - im.height))
        _label(sdr, (c * scw + 6, r * sch + sch - 24), f"{aid}  {e['width']}x{e['height']}", (252, 250, 236, 255))
    ssheet.resize((ssheet.width * 2, ssheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS_DIR / "v6_pilot_trees_2x.png")

    # ---------- before/after: runtime-upscaled V5.2 (left) vs native V6 (right), 2x ----------
    # The V5 baseline is rendered on the fly from the retained v5_* generator (the historical
    # target/flora_previews/v5_snapshot/ predates V5.2 and is NOT a fair V5.2 baseline).
    compare = ["meadow_oak_tall", "meadow_oak_giant", "taiga_fir_giant", "taiga_spruce_tall",
               "savanna_acacia_tall", "desert_palm_tall", "marsh_willow_giant", "jungle_kapok_giant"]
    v5_specs = {sp["id"]: sp for sp in build_v5_specs()}
    old_target = {"Oak": 190, "AutumnOak": 190, "Acacia": 190, "JungleTree": 190, "DeadTree": 186,
                  "Pine": 184, "SnowPine": 184}

    def v5_runtime_sprite(aid: str) -> Image.Image:
        sp = v5_specs[aid]
        rng5 = random.Random(sp["seed"])
        old, _meta = sp["fn"](rng5, *sp["args"], **sp["params"])
        # emulate the retired smooth_terrain upscale-to-target-height (nearest neighbour)
        target = old_target.get(sp["prop_kind"], 190)
        num = max(100, (target * 100) // old.height)
        if old.height * num // 100 > 212:
            num = (212 * 100) // old.height
        if old.width * num // 100 > 250:
            num = (250 * 100) // old.width
        return old.resize((max(1, (old.width * num + 99) // 100), max(1, (old.height * num + 99) // 100)), Image.NEAREST)

    v5_pairs = [(aid, v5_runtime_sprite(aid), _open_entry(by_id[aid])) for aid in compare]
    half_w = max(max(old.width, new.width) for _, old, new in v5_pairs) + 24
    cch = max(max(old.height, new.height) for _, old, new in v5_pairs) + 44
    ccw = 2 * half_w
    rows = (len(compare) + 1) // 2
    csheet = Image.new("RGBA", (2 * ccw, rows * cch), BG_MAP["EmeraldMeadow"])
    cdr = ImageDraw.Draw(csheet)
    for i, (aid, old, im) in enumerate(v5_pairs):
        r, c = divmod(i, 2)
        e = by_id[aid]
        x0, y0 = c * ccw, r * cch
        cdr.rectangle([x0, y0, x0 + ccw - 1, y0 + cch - 1], fill=BG_MAP[e["biome"]])
        csheet.alpha_composite(old, (x0 + half_w // 2 - old.width // 2, y0 + cch - 34 - old.height))
        _label(cdr, (x0 + 6, y0 + cch - 24), f"V5.2 generator + old runtime upscale  {old.width}x{old.height}", (252, 250, 236, 255))
        csheet.alpha_composite(im, (x0 + half_w + half_w // 2 - im.width // 2, y0 + cch - 34 - im.height))
        _label(cdr, (x0 + half_w + 6, y0 + cch - 24), f"V6 native  {im.width}x{im.height}  ({aid})", (252, 250, 236, 255))
    csheet.resize((csheet.width * 2, csheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS_DIR / "v6_vs_v5_trees_2x.png")

if __name__ == "__main__":
    sys.exit(main())
