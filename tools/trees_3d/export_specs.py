#!/usr/bin/env python3
"""Freeze the V6 tree registry / targets and export the data the 3D tree renderer consumes.

The V6 2D generator stays in tools/flora_gen (frozen reference); V7 replaces only the
116 tree sprites with 3D-built, 3/4 top-down renders. IDs, biomes, species, prop kinds,
height classes, ramps and frozen sprite targets are preserved from V6.
"""
from __future__ import annotations
import json, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "tools" / "flora_gen"))
import build_library_v6 as v6  # noqa: E402
import v6_trees  # noqa: E402

TARGETS = HERE / "v6_targets.json"
MANIFEST = REPO / "assets" / "flora" / "manifest.json"
OUT = HERE / "tree_specs.json"


def tones(r):
    return list(r.tones) if r is not None and hasattr(r, "tones") else (list(r) if r is not None else None)


def main():
    if not TARGETS.exists():
        manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
        if manifest.get("schema_version") != 6:
            raise SystemExit("v6_targets.json missing and manifest is no longer V6")
        targets = {a["id"]: [a["width"], a["height"], a["base_offset_y"]] for a in manifest["assets"] if a["category"] == "trees"}
        TARGETS.write_text(json.dumps(targets, indent=1), encoding="utf-8")
    targets = json.loads(TARGETS.read_text(encoding="utf-8"))
    specs = []
    for s in v6.build_v6_specs():
        if s["category"] != "trees":
            continue
        p = dict(s["params"])
        item = {k: s[k] for k in ("id", "biome", "prop_kind", "species", "height_class", "tags", "seed")}
        item["fn"] = s["fn"].__name__
        item["args"] = s["args"]
        item["w"], item["h"], item["v6_base_offset_y"] = targets[s["id"]]
        item["ramp"] = tones(p.get("ramp") or p.get("grass"))
        item["bark"] = tones(p.get("bark")) or [[56, 40, 30], [80, 60, 44], [108, 84, 60], [140, 112, 82], [172, 144, 108]]
        for k in ("snow", "moss", "grass", "grass_ramp"):
            t = tones(p.get(k))
            if t is not None:
                item[k] = t
        if p.get("accent") is not None:
            item["accent"] = list(p["accent"])
        for k in ("shape", "style", "wind", "lean_dir", "wind_dir", "twin", "twin_tier", "lenticels", "plates", "cracks",
                  "strands", "stilt", "aerial", "vines", "fan", "trunks", "sparse", "low", "pad_style", "arms",
                  "trunk_frac", "fronds", "frond_len", "canopy_w", "trunk_h", "crown_w", "crown_h", "top", "leaves",
                  "grass_n", "grass_h", "fallen", "pebbles", "accent_mode", "accent_count", "height", "lean", "bend",
                  "slender", "gap"):
            if k in p:
                item[k] = p[k]
        specs.append(item)
    assert len(specs) == 116, len(specs)
    out = {"layouts": v6_trees.LAYOUTS, "aliases": getattr(v6_trees, "_ALIASES", {}), "trees": specs}
    OUT.write_text(json.dumps(out, indent=1), encoding="utf-8")
    print(f"wrote {OUT} ({len(specs)} trees, {len(v6_trees.LAYOUTS)} layouts)")


if __name__ == "__main__":
    main()
