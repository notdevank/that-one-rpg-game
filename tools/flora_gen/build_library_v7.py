#!/usr/bin/env python3
"""V7 hero tree upgrade builder.

Consumes the 3/4 top-down 3D-rendered + flat-ramp tree sprites produced by
tools/trees_3d/* (render_trees.py -> pixel_post.py) and rebuilds the project-owned
flora atlas: 116 V7 trees + the retained V6 foliage/bush sprites (79). Writes
assets/flora/flora_atlas.png, assets/flora/manifest.json (schema 7), generated Rust
data src/terrain/flora_data.rs and preview boards in target/flora_previews/.
"""
from __future__ import annotations
import json, random, sys, time
from pathlib import Path
from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import build_library_v6 as v6  # noqa: E402

ASSETS = REPO / "assets" / "flora"
PREVIEWS = REPO / "target" / "flora_previews"
RUST_DATA = REPO / "src" / "terrain" / "flora_data.rs"
RENDER_OUT = REPO / "target" / "trees_v7" / "sprites"
TREE_TOOLS = REPO / "tools" / "trees_3d"
REF_MANIFEST = TREE_TOOLS / "v6_manifest_reference.json"

BG_MAP = v6.BG_MAP
_label = v6._label


def main() -> int:
    t0 = time.time()
    ref = json.loads(REF_MANIFEST.read_text(encoding="utf-8"))
    ref_by_id = {a["id"]: a for a in ref["assets"]}
    meta = json.loads((RENDER_OUT / "_meta.json").read_text(encoding="utf-8"))
    specs = {s["id"]: s for s in json.loads((TREE_TOOLS / "tree_specs.json").read_text(encoding="utf-8"))["trees"]}
    errors: list[str] = []
    entries: list[dict] = []
    seen_buffers: dict[bytes, str] = {}

    # ---- 116 V7 trees: validate + copy into assets/flora/trees/<biome>/ ----
    for tid, sp in specs.items():
        src = RENDER_OUT / sp["biome"].lower() / f"{tid}.png"
        m = meta.get(tid)
        if not src.exists() or not m:
            errors.append(f"{tid}: missing rendered sprite")
            continue
        if m.get("errors"):
            errors += [f"{tid}: {e}" for e in m["errors"]]
        dst = ASSETS / "trees" / sp["biome"].lower() / f"{tid}.png"
        dst.parent.mkdir(parents=True, exist_ok=True)
        im = Image.open(src).convert("RGBA")
        im.save(dst, format="PNG", optimize=True)
        raw = im.tobytes()
        if raw in seen_buffers:
            errors.append(f"{tid}: duplicate buffer of {seen_buffers[raw]}")
        seen_buffers[raw] = tid
        entries.append({
            "id": tid, "path": dst.relative_to(REPO).as_posix(), "category": "trees",
            "biome": sp["biome"], "prop_kind": sp["prop_kind"], "species": sp["species"],
            "height_class": sp["height_class"], "tags": list(sp["tags"]),
            "width": im.width, "height": im.height, "base_offset_y": int(m["base_offset_y"]),
            "colors": int(m.get("colors", 0)),
            "source": {
                "kind": "project_owned_v7_3d_render_flat_ramp",
                "tools": ["tools/trees_3d/tree_kit.py", "tools/trees_3d/render_trees.py",
                          "tools/trees_3d/pixel_post.py", "nb3-pixel-scene-craft Road-1 3D pipeline (3/4 top-down camera)"],
                "license": "project-owned",
            },
            "technical_checks_passed": not m.get("errors"),
        })

    # ---- retained 79 V6 flora/bush sprites ----
    for aid, a in sorted(ref_by_id.items()):
        if a["category"] == "trees":
            continue
        dst = REPO / a["path"]
        if not dst.exists():
            errors.append(f"{aid}: retained V6 flora sprite missing at {a['path']}")
            continue
        im = Image.open(dst).convert("RGBA")
        e = {k: a[k] for k in ("id", "path", "category", "biome", "prop_kind", "height_class", "tags", "width", "height", "base_offset_y", "colors", "source")}
        e["width"], e["height"] = im.width, im.height
        e["technical_checks_passed"] = True
        entries.append(e)

    # ---- shelf-pack atlas (2 px pad, 4096 max width, dims multiple of 4) ----
    pad, max_w = 2, 4096
    sorted_e = sorted(entries, key=lambda e: (-e["height"], e["id"]))
    x = y = row_h = used_w = pad
    placements = {}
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
        atlas.alpha_composite(Image.open(REPO / e["path"]).convert("RGBA"), (px, py))
    atlas_path = ASSETS / "flora_atlas.png"
    atlas.save(atlas_path, format="PNG", optimize=True)
    # parity check
    back = Image.open(atlas_path).convert("RGBA")
    ref_atlas = Image.new("RGBA", (aw, ah), (0, 0, 0, 0))
    for e in entries:
        ref_atlas.alpha_composite(Image.open(REPO / e["path"]).convert("RGBA"), (e["atlas_x"], e["atlas_y"]))
    if back.tobytes() != ref_atlas.tobytes():
        errors.append("atlas pixels differ from individual sprites")
    if aw % 4 or ah % 4:
        errors.append(f"atlas dims not multiple of 4: {aw}x{ah}")

    counts = {
        "total": len(entries),
        "trees": sum(1 for e in entries if e["category"] == "trees"),
        "flora_and_bushes": sum(1 for e in entries if e["category"] != "trees"),
    }
    manifest = {
        "schema_version": 7,
        "generated_by": "tools/flora_gen/build_library_v7.py",
        "artcraft_tools": ["tools/trees_3d/tree_kit.py", "tools/trees_3d/render_trees.py", "tools/trees_3d/pixel_post.py",
                           "v6_flora.py / v6_leaves.py / v6_engine.py (retained 79 flora)", "Blender 5.3 (Cycles)"],
        "atlas": {"path": "assets/flora/flora_atlas.png", "width": aw, "height": ah},
        "counts": counts,
        "assets": sorted(entries, key=lambda e: e["id"]),
    }
    (ASSETS / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")

    # ---- generated Rust data ----
    lines = [
        "// @generated by tools/flora_gen/build_library_v7.py — do not edit by hand.",
        "// V7 hero trees: 3D-built, 3/4 top-down orthographic render (one sample = one game pixel),",
        "// flat 5-tone project ramps, 1 px warm-umber outline, 2D grass + contact shadow.",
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
    RUST_DATA.write_text("\n".join(lines), encoding="utf-8")

    write_previews(entries, specs)
    print(f"Atlas {aw}x{ah}; trees {counts['trees']}, flora {counts['flora_and_bushes']}")
    if errors:
        print(f"QA ERRORS ({len(errors)}):")
        for er in errors[:40]:
            print("  -", er)
    else:
        print("QA PASSED: all 195 sprites clean, atlas parity verified")
    print(f"Done in {time.time() - t0:.1f}s")
    return 1 if errors else 0


def v6_reference_sprite(aid: str):
    """the frozen V6 2D sprite for before/after boards (generated on the fly)."""
    spec = {s["id"]: s for s in v6.build_v6_specs()}[aid]
    rng = random.Random(spec["seed"])
    im, _ = spec["fn"](rng, *spec["args"], **spec["params"])
    return im.convert("RGBA")


def write_previews(entries, specs):
    PREVIEWS.mkdir(parents=True, exist_ok=True)
    by_id = {e["id"]: e for e in entries}
    order = ["EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh", "SunlitSavanna",
             "SunbakedDesert", "Rainforest", "HighlandRock", "Coastal"]
    tree_entries = [e for e in entries if e["category"] == "trees"]

    def _open(e): return Image.open(REPO / e["path"]).convert("RGBA")

    # all 116 V7 trees, 1x, 10 biome rows
    cols = 12
    cw = max(e["width"] for e in tree_entries) + 10
    ch = max(e["height"] for e in tree_entries) + 28
    sheet = Image.new("RGBA", (cols * cw, len(order) * ch), (33, 40, 36, 255))
    dr = ImageDraw.Draw(sheet)
    for r, bm in enumerate(order):
        dr.rectangle([0, r * ch, cols * cw, (r + 1) * ch - 1], fill=BG_MAP[bm])
        row_items = sorted([e for e in tree_entries if e["biome"] == bm], key=lambda e: (e["height"], e["id"]))
        _label(dr, (8, r * ch + 4), f"{bm} ({len(row_items)} hero trees, V7 3D-rendered 3/4 top-down)", (250, 250, 244, 255))
        for c, e in enumerate(row_items[:cols]):
            im = _open(e)
            sheet.alpha_composite(im, (c * cw + (cw - im.width) // 2, r * ch + ch - 24 - im.height))
            _label(dr, (c * cw + 4, r * ch + ch - 18), f"{e['species'][:12]} {e['height_class'][:3]} {e['width']}x{e['height']}", (246, 246, 238, 255))
    sheet.save(PREVIEWS / "v7_all_trees_116_1x.png")

    # showcase close-ups 2x
    showcase = ["meadow_oak_giant", "meadow_oak_tall", "taiga_spruce_tall", "taiga_fir_giant",
                "savanna_acacia_tall", "desert_palm_tall", "marsh_willow_giant", "jungle_kapok_giant",
                "autumn_maple_giant", "highland_dead_lightning", "meadow_birch_tall", "marsh_mangrove_mid"]
    showcase = [x for x in showcase if x in by_id]
    scw = max(by_id[a]["width"] for a in showcase) + 48
    sch = max(by_id[a]["height"] for a in showcase) + 40
    rows = (len(showcase) + 3) // 4
    ssheet = Image.new("RGBA", (4 * scw, rows * sch), BG_MAP["EmeraldMeadow"])
    sdr = ImageDraw.Draw(ssheet)
    for i, aid in enumerate(showcase):
        r, c = divmod(i, 4); e = by_id[aid]
        sdr.rectangle([c * scw, r * sch, (c + 1) * scw - 1, (r + 1) * sch - 1], fill=BG_MAP[e["biome"]])
        im = _open(e)
        ssheet.alpha_composite(im, (c * scw + (scw - im.width) // 2, (r + 1) * sch - 34 - im.height))
        _label(sdr, (c * scw + 6, r * sch + sch - 24), f"{aid}  {e['width']}x{e['height']}", (252, 250, 236, 255))
    ssheet.resize((ssheet.width * 2, ssheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS / "v7_pilot_trees_2x.png")

    # V6 vs V7 before/after, 2x
    compare = ["meadow_oak_giant", "taiga_spruce_tall", "alpine_spruce_giant", "desert_palm_tall",
               "savanna_acacia_tall", "marsh_willow_giant", "marsh_mangrove_mid", "jungle_kapok_giant"]
    compare = [x for x in compare if x in by_id]
    pairs = [(aid, v6_reference_sprite(aid), _open(by_id[aid])) for aid in compare]
    half_w = max(max(old.width, new.width) for _, old, new in pairs) + 24
    cch = max(max(old.height, new.height) for _, old, new in pairs) + 44
    ccw = 2 * half_w
    rows = (len(pairs) + 1) // 2
    csheet = Image.new("RGBA", (2 * ccw, rows * cch), BG_MAP["EmeraldMeadow"])
    cdr = ImageDraw.Draw(csheet)
    for i, (aid, old, im) in enumerate(pairs):
        r, c = divmod(i, 2); e = by_id[aid]; x0, y0 = c * ccw, r * cch
        cdr.rectangle([x0, y0, x0 + ccw - 1, y0 + cch - 1], fill=BG_MAP[e["biome"]])
        csheet.alpha_composite(old, (x0 + half_w // 2 - old.width // 2, y0 + cch - 34 - old.height))
        _label(cdr, (x0 + 6, y0 + cch - 24), f"V6 2D generator  {old.width}x{old.height}", (252, 250, 236, 255))
        csheet.alpha_composite(im, (x0 + half_w + half_w // 2 - im.width // 2, y0 + cch - 34 - im.height))
        _label(cdr, (x0 + half_w + 6, y0 + cch - 24), f"V7 3D 3/4  {im.width}x{im.height}  ({aid})", (252, 250, 236, 255))
    csheet.resize((csheet.width * 2, csheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS / "v7_vs_v6_trees_2x.png")


if __name__ == "__main__":
    sys.exit(main())
