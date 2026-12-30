#!/usr/bin/env python3
"""Headless ArtCraft CLI wrapper (vectorcraft-cli + photocraft-cli).

Uses Flatpak-installed ArtCraft apps with explicit filesystem access to
render vector-authored botanical SVGs into crisp RGBA rasters via
vectorcraft-cli, then processes layers/grading/resizing/strokes via
photocraft-cli in batch.
"""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
import threading
from pathlib import Path
from typing import Any

VECTORCRAFT_ID = "ai.storyteller.vectorcraft"
PHOTOCRAFT_ID = "ai.storyteller.photocraft"

# Flatpak bwrap cleans up /run/user/<uid>/.flatpak/.../tmp on exit; serialize flatpak launches.
_VC_LOCK = threading.Lock()
_PC_LOCK = _VC_LOCK


def _run(cmd: list[str], *, check: bool = True, input_text: str | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        cmd,
        input=input_text,
        text=True,
        capture_output=True,
        check=check,
    )


def vectorcraft_convert(
    svg_path: Path,
    png_path: Path,
    width: int,
    height: int,
    *,
    background: str = "transparent",
    fs_root: Path | None = None,
) -> dict[str, Any]:
    """Rasterize an SVG to PNG via vectorcraft-cli."""
    root = str((fs_root or svg_path.parent).resolve())
    out_root = str(png_path.parent.resolve())
    fs_args = [f"--filesystem={root}"]
    if out_root != root:
        fs_args.append(f"--filesystem={out_root}")
    cmd = [
        "flatpak",
        "run",
        *fs_args,
        "--command=vectorcraft-cli",
        VECTORCRAFT_ID,
        "convert",
        str(svg_path.resolve()),
        str(png_path.resolve()),
        "--width",
        str(width),
        "--height",
        str(height),
        "--background",
        background,
    ]
    with _VC_LOCK:
        res = _run(cmd, check=False)
    if res.returncode != 0:
        raise RuntimeError(
            f"vectorcraft-cli failed ({res.returncode}): {res.stderr.strip() or res.stdout.strip()}"
        )
    try:
        return json.loads(res.stdout) if res.stdout.strip() else {}
    except json.JSONDecodeError:
        return {"raw": res.stdout.strip()}


def photocraft_run(
    in_png: Path,
    out_png: Path,
    commands: list[tuple[str, dict[str, Any]]],
    *,
    fs_root: Path | None = None,
) -> list[dict[str, Any]]:
    """Run PhotoCraft engine commands headlessly on an image and save output."""
    root = str((fs_root or in_png.parent).resolve())
    out_root = str(out_png.parent.resolve())
    fs_args = [f"--filesystem={root}"]
    if out_root != root:
        fs_args.append(f"--filesystem={out_root}")
    cmd = [
        "flatpak",
        "run",
        *fs_args,
        "--command=photocraft-cli",
        PHOTOCRAFT_ID,
        "run",
        "--in-place",
        str(in_png.resolve()),
    ]
    for cid, params in commands:
        cmd.extend(["--cmd", cid, "--params", json.dumps(params)])
    cmd.extend(["--out", str(out_png.resolve())])
    with _PC_LOCK:
        res = _run(cmd, check=False)
    if res.returncode != 0:
        raise RuntimeError(
            f"photocraft-cli failed ({res.returncode}): {res.stderr.strip() or res.stdout.strip()}"
        )
    out_lines = []
    for line in res.stdout.splitlines():
        line = line.strip()
        if line.startswith("{"):
            try:
                out_lines.append(json.loads(line))
            except json.JSONDecodeError:
                pass
    return out_lines


def render_svg_via_artcraft(
    svg_text: str,
    out_png: Path,
    width: int,
    height: int,
    *,
    supersample: int = 2,
    posterize_levels: int | None = None,
    saturation: int = 0,
    brightness: int = 0,
    contrast: int = 0,
    work_dir: Path | None = None,
) -> None:
    """Render SVG via vectorcraft-cli (supersampled) then nearest-snap + grade via photocraft-cli."""
    out_png.parent.mkdir(parents=True, exist_ok=True)
    owns_tmp = work_dir is None
    tmp_ctx = tempfile.TemporaryDirectory(prefix="artcraft_") if owns_tmp else None
    wdir = Path(tmp_ctx.name) if tmp_ctx else work_dir
    assert wdir is not None
    wdir.mkdir(parents=True, exist_ok=True)
    try:
        stem = out_png.stem
        svg_path = wdir / f"{stem}.svg"
        hi_png = wdir / f"{stem}_hi.png"
        pc_in = wdir / f"{stem}_pcin.png"
        svg_path.write_text(svg_text, encoding="utf-8")

        ss_w = max(1, width * supersample)
        ss_h = max(1, height * supersample)
        vectorcraft_convert(svg_path, hi_png, ss_w, ss_h, background="transparent", fs_root=wdir)

        pc_cmds: list[tuple[str, dict[str, Any]]] = []
        if supersample != 1:
            pc_cmds.append(
                (
                    "image.imageSize",
                    {"width": width, "height": height, "units": "px", "resample": "nearest"},
                )
            )
        if saturation != 0:
            pc_cmds.append(("image.adjustments.hueSaturation", {"saturation": saturation}))
        if brightness != 0 or contrast != 0:
            pc_cmds.append(
                (
                    "image.adjustments.brightnessContrast",
                    {"brightness": brightness, "contrast": contrast},
                )
            )
        if posterize_levels is not None:
            pc_cmds.append(("image.adjustments.posterize", {"levels": posterize_levels}))

        if pc_cmds:
            pc_in.write_bytes(hi_png.read_bytes())
            photocraft_run(pc_in, out_png, pc_cmds, fs_root=wdir)
        else:
            out_png.write_bytes(hi_png.read_bytes())
    finally:
        if tmp_ctx is not None:
            tmp_ctx.cleanup()
