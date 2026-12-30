#!/usr/bin/env python3
"""Pixel comparison of a candidate image against a golden reference.

Goldens live under godot/tests/golden/ (see manifest.json there):
  * water files: raw RGBA8 (`*.rgba`) with geometry from manifest.json; PNG previews also exist
  * player files: PNG (per-frame, per-anim sheet, atlas) or raw `atlas.rgba` with manifest.json

Usage:
  python3 godot/tests/golden/compare.py GOLDEN CANDIDATE [options]

  GOLDEN / CANDIDATE may be .rgba (geometry looked up via manifest.json) or .png/.jpg/.bmp.
  For a golden `.rgba`, its size is read from the nearest manifest.json (searching the golden's
  directory and the repo's golden root). A candidate `.rgba` reuses the golden's dimensions.

Options:
  --threshold N     per-channel abs diff counted as mismatch (default 0; 0 = exact)
  --json            emit a machine-readable JSON result on stdout
  --diff-out PATH   write a visual diff PNG (8x amplified abs diff, red where > threshold)
  --quiet           only the exit code (0 match, 1 mismatch, 2 error)

Exit codes: 0 = no channel differs by more than threshold, 1 = mismatch, 2 = usage/IO error.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

try:
    import numpy as np
    from PIL import Image
except Exception as exc:  # pragma: no cover
    print(f"compare.py requires numpy and Pillow: {exc}", file=sys.stderr)
    sys.exit(2)

GOLDEN_ROOT = Path(__file__).resolve().parent


def _manifest_sizes(golden_root: Path):
    """Map absolute raw-file path -> (w, h) for every manifest under golden_root."""
    sizes = {}

    def visit(node, manifest_path):
        if isinstance(node, dict):
            if isinstance(node.get("path"), str) and isinstance(node.get("w"), int):
                p = (manifest_path.parent / node["path"]).resolve()
                sizes[p] = (node["w"], node["h"])
            for v in node.values():
                visit(v, manifest_path)
        elif isinstance(node, list):
            for v in node:
                visit(v, manifest_path)

    for mf in sorted(golden_root.rglob("manifest.json")):
        try:
            visit(json.loads(mf.read_text()), mf)
        except Exception:
            continue
    return sizes


def _load(path: Path, manifest_sizes, dims=None):
    """Return (HxWx4 uint8 array, (w,h))."""
    if path.suffix.lower() == ".rgba":
        if dims is None:
            dims = manifest_sizes.get(path.resolve())
        if dims is None:
            raise SystemExit(
                f"cannot determine dimensions for raw {path}: no manifest entry; "
                "pass a PNG instead or add the file to a manifest.json"
            )
        w, h = dims
        raw = np.fromfile(path, dtype=np.uint8)
        if raw.size != w * h * 4:
            raise SystemExit(
                f"raw size mismatch for {path}: {raw.size} bytes, expected {w*h*4} ({w}x{h}x4)"
            )
        return raw.reshape(h, w, 4), (w, h)
    img = Image.open(path)
    if img.mode != "RGBA":
        img = img.convert("RGBA")
    arr = np.asarray(img, dtype=np.uint8)
    return arr, (arr.shape[1], arr.shape[0])


def compare(golden_path: Path, candidate_path: Path, threshold: int = 0, diff_out: Path | None = None):
    manifest_sizes = _manifest_sizes(GOLDEN_ROOT)
    g, (gw, gh) = _load(golden_path, manifest_sizes)
    c, (cw, ch) = _load(candidate_path, manifest_sizes, dims=(gw, gh))
    result = {
        "golden": str(golden_path),
        "candidate": str(candidate_path),
        "golden_w": gw,
        "golden_h": gh,
        "candidate_w": cw,
        "candidate_h": ch,
        "threshold": threshold,
    }
    if (gw, gh) != (cw, ch):
        result.update({"error": "dimension mismatch", "match": False})
        return result

    diff = np.abs(g.astype(np.int16) - c.astype(np.int16))
    per_pixel_max = diff.max(axis=2)
    mismatch_mask = per_pixel_max > threshold
    mismatch_pixels = int(mismatch_mask.sum())
    total_pixels = gw * gh
    result.update(
        {
            "pixels": total_pixels,
            "mismatch_pixels": mismatch_pixels,
            "mismatch_pct": round(100.0 * mismatch_pixels / total_pixels, 4),
            "mismatch_channels": int((diff > threshold).sum()),
            "max_channel_diff": int(diff.max()) if diff.size else 0,
            "mean_abs_diff": round(float(diff.mean()) if diff.size else 0.0, 6),
            "exact_equal": bool((diff == 0).all()),
            "match": mismatch_pixels == 0,
        }
    )
    if mismatch_pixels:
        ys, xs = np.nonzero(mismatch_mask)
        i = 0
        result["first_mismatch"] = {
            "x": int(xs[i]),
            "y": int(ys[i]),
            "golden_rgba": [int(v) for v in g[ys[i], xs[i]]],
            "candidate_rgba": [int(v) for v in c[ys[i], xs[i]]],
        }
        # per-channel max for diagnostics
        result["max_diff_rgba"] = [int(v) for v in diff.reshape(-1, 4).max(axis=0)]
    if diff_out is not None:
        amp = np.clip(diff.astype(np.int32) * 8, 0, 255).astype(np.uint8)
        amp[..., 3] = 255
        red = mismatch_mask & ((diff.sum(axis=2)) > 0)
        amp[red] = [255, 0, 0, 255]
        Image.fromarray(amp, "RGBA").save(diff_out)
        result["diff_out"] = str(diff_out)
    return result


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("golden", type=Path)
    ap.add_argument("candidate", type=Path)
    ap.add_argument("--threshold", type=int, default=0)
    ap.add_argument("--json", action="store_true", dest="as_json")
    ap.add_argument("--diff-out", type=Path, default=None)
    ap.add_argument("--quiet", action="store_true")
    args = ap.parse_args(argv)

    if not args.golden.exists():
        print(f"golden not found: {args.golden}", file=sys.stderr)
        return 2
    if not args.candidate.exists():
        print(f"candidate not found: {args.candidate}", file=sys.stderr)
        return 2

    res = compare(args.golden, args.candidate, args.threshold, args.diff_out)

    if args.as_json:
        print(json.dumps(res, indent=2))
    elif not args.quiet:
        if "error" in res:
            print(f"ERROR: {res['error']} (golden {res['golden_w']}x{res['golden_h']} vs candidate {res['candidate_w']}x{res['candidate_h']})")
        else:
            print(
                f"{'MATCH' if res['match'] else 'MISMATCH'}: "
                f"{res['mismatch_pixels']}/{res['pixels']} px differ (>{res['threshold']}), "
                f"max channel diff {res['max_channel_diff']}, mean abs diff {res['mean_abs_diff']}"
            )
            if "first_mismatch" in res:
                fm = res["first_mismatch"]
                print(
                    f"  first mismatch at ({fm['x']},{fm['y']}): golden {tuple(fm['golden_rgba'])} "
                    f"vs candidate {tuple(fm['candidate_rgba'])}"
                )
    return 0 if res.get("match") else 1


if __name__ == "__main__":
    sys.exit(main())
