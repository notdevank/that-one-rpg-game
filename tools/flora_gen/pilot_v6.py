#!/usr/bin/env python3
"""V6 hero-art pilot: render a few representative trees + foliage at the new native sizes.

Uses the frozen V5 registry/spec table, rescales tree dimensions to the V6 height-class
targets, and renders through the v6_* modules. Output: /tmp/v6_pilot/*.png + comparison sheets.
"""
from __future__ import annotations

import json
import random
import sys
from pathlib import Path

from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parent))

import v6_trees, v6_flora
from build_library_v5 import build_v5_specs, TS

REPO_ROOT = Path(__file__).resolve().parents[2]
OUT = Path("/tmp/v6_pilot")
OUT.mkdir(parents=True, exist_ok=True)

V6_TARGET_H = {"sapling": 72, "small": 110, "medium": 142, "tall": 172, "giant": 204}


def v6_fn(name: str):
    for mod in (v6_trees, v6_flora):
        if hasattr(mod, name):
            return getattr(mod, name)
    raise KeyError(name)


def rescale_tree_spec(spec: dict, manifest: dict) -> tuple[list, dict]:
    if spec["category"] != "trees":
        return list(spec["args"]), dict(spec["params"])
    m = manifest[spec["id"]]
    f = V6_TARGET_H[spec["height_class"]] / m["height"]
    args = list(spec["args"])
    params = dict(spec["params"])
    # preserve the aspect ratio while scaling to the new class height
    if len(args) >= 2:
        args[0] = max(8, round(args[0] * f))
        args[1] = max(8, round(args[1] * f))
    else:
        if "w" in params:
            params["w"] = max(8, round(params["w"] * f))
        if "h" in params:
            params["h"] = max(8, round(params["h"] * f))
    return args, params


def render_subset(ids: list[str], manifest: dict) -> dict[str, Image.Image]:
    specs = {s["id"]: s for s in build_v5_specs()}
    out = {}
    for aid in ids:
        spec = specs[aid]
        args, params = rescale_tree_spec(spec, manifest)
        fn = v6_fn(spec["fn"].__name__)
        rng = random.Random(spec["seed"])
        im, meta = fn(rng, *args, **params)
        im.save(OUT / f"{aid}.png")
        out[aid] = im
        print(f"{aid:28s} {spec['height_class']:8s} {im.size[0]}x{im.size[1]} (target ~{V6_TARGET_H.get(spec['height_class'], '-')})")
    return out


def sheet(imgs: list[tuple[str, Image.Image]], path: Path, bg=(72, 108, 74, 255), scale=2, gap=16) -> None:
    w = sum(i.width for _, i in imgs) + gap * (len(imgs) + 1)
    h = max(i.height for _, i in imgs) + gap * 2 + 14
    s = Image.new("RGBA", (w, h), bg)
    dr = ImageDraw.Draw(s)
    x = gap
    for name, im in imgs:
        s.alpha_composite(im, (x, h - gap - im.height))
        dr.text((x, 4), name, fill=(245, 245, 235, 255))
        x += im.width + gap
    s = s.resize((s.width * scale, s.height * scale), Image.NEAREST)
    s.convert("RGB").save(path)
    print("wrote", path, s.size)


if __name__ == "__main__":
    manifest = {a["id"]: a for a in json.loads((REPO_ROOT / "assets/flora/manifest.json").read_text())["assets"]}
    pilot_ids = sys.argv[1:] or [
        "meadow_oak_sapling", "meadow_oak_small", "meadow_oak_medium", "meadow_oak_tall", "meadow_oak_giant",
        "taiga_spruce_tall", "taiga_fir_giant", "savanna_acacia_tall", "desert_palm_tall",
        "marsh_willow_giant", "jungle_kapok_giant", "autumn_maple_giant", "highland_dead_lightning",
        "bush_meadow_round", "bush_meadow_wide", "bush_jungle_jade", "fern_meadow", "flower_meadow_daisy",
    ]
    res = render_subset(pilot_ids, manifest)
    # group sheets: trees (giant showcase) and everything 1:1
    trees = [(k, v) for k, v in res.items() if manifest[k]["category"] == "trees"]
    flora = [(k, v) for k, v in res.items() if manifest[k]["category"] != "trees"]
    sheet(trees, OUT / "pilot_trees_1x.png", scale=1)
    sheet(trees, OUT / "pilot_trees_2x.png", scale=2)
    if flora:
        sheet(flora, OUT / "pilot_flora_3x.png", scale=3)
