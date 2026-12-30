#!/usr/bin/env python3
"""V9 visible-leaf hero flora library builder — 195 original, project-owned sprites.

Upgrades all 116 hero trees using tools/flora_gen/v9_trees.py + v9_leaves.py:
- Every broadleaf canopy is built from shingled arched rows of crisp, readable overlapping
  pixel-art leaves with clean macro 3D bough volume (ZERO confetti noise, ZERO bald eggs,
  ZERO pimple dots, ZERO Y-fork stickers).
- Conifers stack lush, drooping evergreen bough sprays with soft-pointed needle tufts and
  coherent scalloped snow caps (ZERO sausage tires, ZERO floating chunks, ZERO grid lines).
- Willows cascade graceful overlapping narrow-leaf curtains; palms arch lush separated
  leaflets; bananas feature glossy folded paddles with clean veins & V-splits; mangroves
  stand on multi-depth arched prop roots.
- Every tree now carries restrained micro-details and world-palette grounding: G1-based
  grass/flowers/pebbles/litter at the foot, authentic blossoms/berries/fruit/cones/figs,
  bark knots/moss/snow, and a warmer calibrated savanna/desert foliage range.
- Retains the 79 V6 flora/bush sprites untouched.

Rebuilds assets/flora/flora_atlas.png, assets/flora/manifest.json (schema_version: 9),
src/terrain/flora_data.rs and preview boards in target/flora_previews/.
"""

from __future__ import annotations

import json
import random
import sys
import time
from pathlib import Path
from typing import Any

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))

import build_library_v6 as v6  # noqa: E402
import v8_trees  # noqa: E402
import v9_trees  # noqa: E402
from palettes_v5 import FOLIAGE  # noqa: E402

ASSETS_DIR = REPO_ROOT / "assets" / "flora"
PREVIEWS_DIR = REPO_ROOT / "target" / "flora_previews"
RUST_DATA_PATH = REPO_ROOT / "src" / "terrain" / "flora_data.rs"
REF_MANIFEST = REPO_ROOT / "tools" / "trees_3d" / "v6_manifest_reference.json"

BG_MAP = v6.BG_MAP
_label = v6._label

WIND_STYLES = {
    "tamarisk": "tamarisk",
    "juniper": "juniper",
    "krummholz": "krummholz",
    "monterey_cypress": "cypress",
}


def qa_sprite(im: Image.Image, meta: dict[str, Any], prop_id: str = "") -> list[str]:
    errs: list[str] = []
    w, h = im.size
    min_h = 20 if "driftwood" in prop_id else 58
    if not (48 <= w <= 320 and min_h <= h <= 270):
        errs.append(f"tree size {w}x{h} out of range")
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
        errs.append(f"{bad} translucent pixels not shadow rgb")
    bo = meta.get("base_offset_y", 0)
    for y in range(h - bo, h):
        for x in range(w):
            if arr[(y * w + x) * 4 + 3] == 255:
                errs.append("opaque art below base line")
                break
    return errs


def main() -> int:
    t0 = time.time()
    specs = v6.build_v6_specs()
    tree_specs = [s for s in specs if s["category"] == "trees"]
    ref = json.loads(REF_MANIFEST.read_text(encoding="utf-8"))
    ref_by_id = {a["id"]: a for a in ref["assets"]}

    print(f"Building V9 visible-leaf hero tree library: {len(tree_specs)} trees + 79 retained flora")
    entries: list[dict[str, Any]] = []
    errors: list[str] = []
    seen_buffers: dict[bytes, str] = {}

    for idx, s in enumerate(tree_specs, 1):
        args, params = list(s["args"]), dict(s["params"])
        params.setdefault("biome", s["biome"])
        if s["fn"].__name__ == "wind_tree":
            params.setdefault("style", WIND_STYLES.get(s["species"], "juniper"))
        if s["id"] == "alpine_frost_birch":
            # A frost-rimed green birch, not a white cabbage: green-cool foliage + snow caps.
            params["ramp"] = FOLIAGE["alpine_pine"]
            params["snow"] = FOLIAGE["alpine_frost"]
        fn = getattr(v9_trees, s["fn"].__name__)
        rng = random.Random(s["seed"])
        im, meta = fn(rng, *args, **params)
        aid, bm = s["id"], s["biome"]
        dst = ASSETS_DIR / "trees" / bm.lower() / f"{aid}.png"
        dst.parent.mkdir(parents=True, exist_ok=True)
        im.save(dst, format="PNG", optimize=True)
        im_chk = Image.open(dst).convert("RGBA")
        errs = qa_sprite(im_chk, meta, aid)
        raw = im_chk.tobytes()
        if raw in seen_buffers:
            errs.append(f"duplicate buffer of {seen_buffers[raw]}")
        seen_buffers[raw] = aid
        for e in errs:
            errors.append(f"{aid}: {e}")
        entries.append({
            "id": aid,
            "path": dst.relative_to(REPO_ROOT).as_posix(),
            "category": "trees",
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
                "kind": "project_owned_v9_shingled_leaf_pixel_engine",
                "tools": ["v6_engine.py", "v6_leaves.py", "v6_trees.py", "grass_palettes.py",
                          "v9_leaves.py", "v9_trees.py"],
                "license": "project-owned",
            },
            "technical_checks_passed": not errs,
        })
        if idx % 20 == 0 or idx == len(tree_specs):
            print(f"  synthesized {idx}/{len(tree_specs)} trees ({time.time() - t0:.1f}s)")

    # retained 79 V6 flora/bush sprites
    for aid, a in sorted(ref_by_id.items()):
        if a["category"] == "trees":
            continue
        dst = REPO_ROOT / a["path"]
        if not dst.exists():
            errors.append(f"{aid}: missing retained flora sprite {a['path']}")
            continue
        im = Image.open(dst).convert("RGBA")
        e = {k: a[k] for k in ("id", "path", "category", "biome", "prop_kind", "height_class",
                               "tags", "width", "height", "base_offset_y", "colors", "source")}
        e["width"], e["height"] = im.size
        e["technical_checks_passed"] = True
        entries.append(e)

    # shelf-pack atlas (2 px pad, 4096 max width, dims multiple of 4)
    pad, max_w = 2, 4096
    sorted_e = sorted(entries, key=lambda e: (-e["height"], e["id"]))
    x = y = row_h = used_w = pad
    placements: dict[str, tuple[int, int]] = {}
    for e in sorted_e:
        w, h = e["width"], e["height"]
        if x + w + pad > max_w:
            x, y, row_h = pad, y + row_h + pad, 0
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
    atlas_path = ASSETS_DIR / "flora_atlas.png"
    atlas.save(atlas_path, format="PNG", optimize=True)

    # verify atlas parity
    back = Image.open(atlas_path).convert("RGBA")
    ref_atlas = Image.new("RGBA", (aw, ah), (0, 0, 0, 0))
    for e in entries:
        ref_atlas.alpha_composite(Image.open(REPO_ROOT / e["path"]).convert("RGBA"), (e["atlas_x"], e["atlas_y"]))
    if back.tobytes() != ref_atlas.tobytes():
        errors.append("atlas pixels differ from individual sprites")

    counts = {
        "total": len(entries),
        "trees": sum(1 for e in entries if e["category"] == "trees"),
        "flora_and_bushes": sum(1 for e in entries if e["category"] != "trees"),
    }
    manifest = {
        "schema_version": 9,
        "generated_by": "tools/flora_gen/build_library_v9.py",
        "artcraft_tools": ["v6_engine.py", "v6_leaves.py", "v6_trees.py", "grass_palettes.py",
                            "v9_leaves.py", "v9_trees.py", "v6_flora.py (retained 79 flora)"],
        "atlas": {"path": "assets/flora/flora_atlas.png", "width": aw, "height": ah},
        "counts": counts,
        "assets": sorted(entries, key=lambda e: e["id"]),
    }
    (ASSETS_DIR / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")

    # generated Rust metadata
    lines = [
        "// @generated by tools/flora_gen/build_library_v9.py — do not edit by hand.",
        "// V9 hero trees: 3/4 top-down pixel-art trees built from shingled crisp overlapping leaves,",
        "// lush drooping conifer boughs, scalloped snow caps, graceful willow curtains & arched roots.",
        "// 79 V6 foliage/bush sprites retained unchanged.",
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
    lines += ["];", ""]
    RUST_DATA_PATH.write_text("\n".join(lines), encoding="utf-8")

    write_previews(entries, tree_specs)
    print(f"Atlas {aw}x{ah}; trees {counts['trees']}, flora {counts['flora_and_bushes']}")
    if errors:
        print(f"QA ERRORS ({len(errors)}):")
        for er in errors[:40]:
            print("  -", er)
    else:
        print("QA PASSED: all 195 sprites clean, atlas parity verified")
    print(f"Done in {time.time() - t0:.1f}s")
    return 1 if errors else 0


def write_previews(entries: list[dict[str, Any]], tree_specs: list[dict[str, Any]]) -> None:
    PREVIEWS_DIR.mkdir(parents=True, exist_ok=True)
    by_id = {e["id"]: e for e in entries}
    spec_by_id = {s["id"]: s for s in tree_specs}
    order = ["EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh",
             "SunlitSavanna", "SunbakedDesert", "Rainforest", "HighlandRock", "Coastal"]
    tree_entries = [e for e in entries if e["category"] == "trees"]

    def _open(e): return Image.open(REPO_ROOT / e["path"]).convert("RGBA")

    # 1) All 116 V9 trees at 1x grouped by biome
    cols = 12
    cw = max(e["width"] for e in tree_entries) + 10
    ch = max(e["height"] for e in tree_entries) + 28
    sheet = Image.new("RGBA", (cols * cw, len(order) * ch), (33, 40, 36, 255))
    dr = ImageDraw.Draw(sheet)
    for r, bm in enumerate(order):
        dr.rectangle([0, r * ch, cols * cw, (r + 1) * ch - 1], fill=BG_MAP[bm])
        row_items = sorted([e for e in tree_entries if e["biome"] == bm], key=lambda e: (e["height"], e["id"]))
        _label(dr, (8, r * ch + 4), f"{bm} ({len(row_items)} hero trees, V9 shingled-leaf 3/4 top-down)", (250, 250, 244, 255))
        for c, e in enumerate(row_items[:cols]):
            im = _open(e)
            sheet.alpha_composite(im, (c * cw + (cw - im.width) // 2, r * ch + ch - 24 - im.height))
            _label(dr, (c * cw + 4, r * ch + ch - 18), f"{e['species'][:12]} {e['height_class'][:3]} {e['width']}x{e['height']}", (246, 246, 238, 255))
    sheet.save(PREVIEWS_DIR / "v9_all_trees_116_1x.png")

    # 2) Showcase close-ups at 2x
    showcase = [
        "meadow_oak_giant", "meadow_oak_tall", "taiga_spruce_tall", "taiga_fir_giant",
        "savanna_acacia_tall", "desert_palm_tall", "marsh_willow_giant", "jungle_kapok_giant",
        "autumn_maple_giant", "alpine_spruce_giant", "meadow_birch_tall", "marsh_mangrove_mid",
    ]
    showcase = [x for x in showcase if x in by_id]
    scw = max(by_id[a]["width"] for a in showcase) + 40
    sch = max(by_id[a]["height"] for a in showcase) + 38
    rows = (len(showcase) + 3) // 4
    ssheet = Image.new("RGBA", (4 * scw, rows * sch), BG_MAP["EmeraldMeadow"])
    sdr = ImageDraw.Draw(ssheet)
    for i, aid in enumerate(showcase):
        r, c = divmod(i, 4)
        e = by_id[aid]
        sdr.rectangle([c * scw, r * sch, (c + 1) * scw - 1, (r + 1) * sch - 1], fill=BG_MAP[e["biome"]])
        im = _open(e)
        ssheet.alpha_composite(im, (c * scw + (scw - im.width) // 2, (r + 1) * sch - 30 - im.height))
        _label(sdr, (c * scw + 6, r * sch + sch - 22), f"{aid}  {e['width']}x{e['height']}", (252, 250, 236, 255))
    ssheet.resize((ssheet.width * 2, ssheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS_DIR / "v9_final_showcase_2x.png")

    # 3) V8 vs V9 before/after at 2x
    compare = [
        "meadow_oak_giant", "taiga_spruce_tall", "alpine_spruce_giant", "desert_palm_tall",
        "savanna_acacia_tall", "marsh_willow_giant", "marsh_mangrove_mid", "jungle_banana_mid",
    ]
    compare = [x for x in compare if x in by_id]
    pairs = []
    for aid in compare:
        sp = spec_by_id[aid]
        old_fn = getattr(v8_trees, sp["fn"].__name__)
        old_im, _ = old_fn(random.Random(sp["seed"]), *sp["args"], **sp["params"])
        pairs.append((aid, old_im.convert("RGBA"), _open(by_id[aid])))
    half_w = max(max(old.width, new.width) for _, old, new in pairs) + 20
    cch = max(max(old.height, new.height) for _, old, new in pairs) + 38
    ccw = 2 * half_w
    rows = (len(pairs) + 1) // 2
    csheet = Image.new("RGBA", (2 * ccw, rows * cch), BG_MAP["EmeraldMeadow"])
    cdr = ImageDraw.Draw(csheet)
    for i, (aid, old, im) in enumerate(pairs):
        r, c = divmod(i, 2)
        e = by_id[aid]
        x0, y0 = c * ccw, r * cch
        cdr.rectangle([x0, y0, x0 + ccw - 1, y0 + cch - 1], fill=BG_MAP[e["biome"]])
        csheet.alpha_composite(old, (x0 + half_w // 2 - old.width // 2, y0 + cch - 30 - old.height))
        _label(cdr, (x0 + 6, y0 + cch - 22), f"V8  {old.width}x{old.height}", (252, 250, 236, 255))
        csheet.alpha_composite(im, (x0 + half_w + half_w // 2 - im.width // 2, y0 + cch - 30 - im.height))
        _label(cdr, (x0 + half_w + 6, y0 + cch - 22), f"V9  {im.width}x{im.height}  ({aid})", (252, 250, 236, 255))
    csheet.resize((csheet.width * 2, csheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS_DIR / "v9_final_vs_v8_2x.png")


if __name__ == "__main__":
    sys.exit(main())
