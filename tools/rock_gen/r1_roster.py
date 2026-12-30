"""R2 roster: 266 rock / boulder / giant formation recipes (216 faceted + 50 smooth).

All recipes are expressed in normalized art-box units:
  * x offsets / widths are fractions of the art width  (aw = target_w - 2)
  * y offsets / heights are fractions of the art height (ah = target_h - bo)
  * dy is relative to the art base line, negative = up.
``instantiate(entry)`` converts them to pixel specs for ``build_spec``.

The recipes are hand-authored per biome so silhouettes, caps and dressing
differ by biome identity (not palette swaps of one shape).
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Optional, Sequence

import numpy as np

from palettes_r1 import CATEGORY_BY_CLASS, STYLES


# ---------------------------------------------------------------------------
# entry / piece / op builders
# ---------------------------------------------------------------------------
def stable_seed(s: str) -> int:
    h = 2166136261
    for ch in s.encode("utf-8"):
        h = ((h ^ ch) * 16777619) & 0xFFFFFFFF
    return h


def E(eid: str, biome: str, size_class: str, archetype: str, tags: Sequence[str],
      w: int, h: int, bo: int, pieces: Sequence[dict], ops: Sequence[dict] = (),
      category: Optional[str] = None) -> dict[str, Any]:
    cat = category or ("special" if biome == "Special" else CATEGORY_BY_CLASS[size_class])
    return {
        "id": eid, "biome": biome, "category": cat, "size_class": size_class,
        "archetype": archetype, "tags": list(tags),
        "target_w": int(w), "target_h": int(h), "bo": int(bo),
        "seed": stable_seed(eid), "recipe": {"pieces": list(pieces), "ops": list(ops)},
    }


def P(w: float, h: float, kind: str = "dodeca", *, dx: float = 0.0, dy: float = 0.0,
      **kw: Any) -> dict[str, Any]:
    d: dict[str, Any] = {"w": w, "h": h, "kind": kind, "dx": dx, "dy": dy}
    d.update(kw)
    return d


def cap(name: str, core: float = 0.16, drips: int = 2, **kw: Any) -> dict[str, Any]:
    d: dict[str, Any] = {"name": name, "core": core, "drips": drips}
    d.update(kw)
    return d


def strata(band_h: float = 0.15, pattern: Sequence[int] = (0, -1, 0, 1, 0),
           fy0: float = 0.36, fy1: float = 1.0, slope: float = 0.05, **kw: Any) -> dict[str, Any]:
    d: dict[str, Any] = {"band_h": band_h, "pattern": tuple(pattern), "fy0": fy0, "fy1": fy1, "slope": slope}
    d.update(kw)
    return d


def grass_op(kit: "Kit", dx: float, dy: float = 0.0, blades: int = 4, h: float = 0.14,
             spread: int = 2, lean: float = 0.0, cap_name: Optional[str] = None) -> dict[str, Any]:
    return {"op": "grass", "dx": dx, "dy": dy, "blades": blades, "h": h, "spread": spread,
            "lean": lean, "cap": cap_name or kit.grass}


def patch_op(kit: "Kit", dx: float, dy: float, rx: float = 0.14, ry: float = 0.055,
             cap_name: Optional[str] = None, deep: bool = False, tones: Optional[Sequence[int]] = None,
             hi: bool = True, top_only: bool = True) -> dict[str, Any]:
    d: dict[str, Any] = {"op": "patch", "dx": dx, "dy": dy, "rx": rx, "ry": ry,
                         "cap": cap_name or (kit.patch or kit.cap), "deep": deep, "hi": hi,
                         "top_only": top_only}
    if tones is not None:
        d["tones"] = list(tones)
    return d


def foot_patch_op(kit: "Kit", dx: float, dy: float = -0.045, rx: float = 0.09, ry: float = 0.05,
                  cap_name: Optional[str] = None, deep: bool = True) -> dict[str, Any]:
    """Tiny moss/lichen clump tucked at the rock foot (base line overlap, never mid-face)."""
    return patch_op(kit, dx, dy, rx, ry, cap_name=cap_name, deep=deep, top_only=False)


def leaves_op(kit: "Kit", dx: float, dy: float, rx: float = 0.22, ry: float = 0.08,
              count: int = 4, caps: Optional[Sequence[str]] = None, only_top: bool = True) -> dict[str, Any]:
    return {"op": "leaves", "dx": dx, "dy": dy, "rx": rx, "ry": ry, "count": count,
            "caps": list(caps or kit.leaves), "only_top": only_top}


def litter_op(kit: "Kit", dx: float, dy: float, rx: float = 0.2, ry: float = 0.03,
              count: int = 3, caps: Optional[Sequence[str]] = None) -> dict[str, Any]:
    return {"op": "litter", "dx": dx, "dy": dy, "rx": rx, "ry": ry, "count": count,
            "caps": list(caps or kit.leaves)}


def crack_op(kit: "Kit", dx: float, dy: float, length: float = 0.28, branch: bool = False,
             wide: bool = False) -> dict[str, Any]:
    return {"op": "crack", "dx": dx, "dy": dy, "length": length, "branch": branch, "wide": wide}


def dust_op(kit: "Kit", dx: float, dy: float, rx: float = 0.2, ry: float = 0.08,
            count: int = 5, cap_name: str = "sand", only_top: bool = True) -> dict[str, Any]:
    return {"op": "dust", "dx": dx, "dy": dy, "rx": rx, "ry": ry, "count": count,
            "cap": cap_name, "only_top": only_top}


def barn_op(kit: "Kit", dx: float, dy: float, rx: float = 0.2, ry: float = 0.1, count: int = 5,
            tones: Optional[Sequence[int]] = None) -> dict[str, Any]:
    d: dict[str, Any] = {"op": "barnacles", "dx": dx, "dy": dy, "rx": rx, "ry": ry,
                         "count": count, "cap": "barnacle"}
    if tones is not None:
        d["tones"] = list(tones)
    return d


def vine_op(kit: "Kit", dx: float, dy: float, length: float = 0.4,
            cap_name: Optional[str] = None, leaves: bool = True) -> dict[str, Any]:
    return {"op": "vine", "dx": dx, "dy": dy, "length": length, "cap": cap_name or kit.cap, "leaves": leaves}


def kelp_op(kit: "Kit", dx: float, dy: float, length: float = 0.4, leaves: bool = True) -> dict[str, Any]:
    return {"op": "kelp", "dx": dx, "dy": dy, "length": length, "cap": "kelp", "leaves": leaves}


def glint_op(dx: float, dy: float, color: Sequence[int] = (255, 255, 255), count: int = 2,
             min_tone: int = 4) -> dict[str, Any]:
    return {"op": "glint", "dx": dx, "dy": dy, "color": tuple(color), "count": count, "min_tone": min_tone}


# ---------------------------------------------------------------------------
# biome detail kits
# ---------------------------------------------------------------------------
@dataclass(frozen=True)
class Kit:
    biome: str
    cap: str
    grass: str
    patch: str
    leaves: tuple[str, ...] = ()
    strata_pat: tuple[int, ...] = (0, -1, 0, 1, 0)
    flower: Optional[str] = None
    dust: bool = False
    # biome-specific pebble / small-rock silhouettes (so pebbles are not
    # palette swaps of one shape across biomes)
    pebble_shapes: tuple[str, ...] = ("hull", "prism5", "cube", "prism4")
    small_shapes: tuple[str, ...] = ("hull", "cube", "prism5", "dodeca")
    boulder_shapes: tuple[str, ...] = ("cube", "dodeca", "prism5", "hull")
    split_shapes: tuple[str, ...] = ("cube", "prism5")
    comp_shapes: tuple[str, ...] = ("hull", "prism5", "cube", "dodeca")
    hero_style: str = "boss"
    tor_style: str = "classic"
    menhir_style: str = "broad"
    arch_style: str = "classic"
    ledge_side: int = -1
    shelf_side: int = -1


KITS: dict[str, Kit] = {
    "EmeraldMeadow": Kit(
        "EmeraldMeadow", cap="moss", grass="grass", patch="moss", flower="flower_white",
        pebble_shapes=("hull", "dodeca", "prism5", "cube"),
        small_shapes=("hull", "dodeca", "cube", "prism5"),
        boulder_shapes=("dodeca", "cube", "hull", "prism5"),
        split_shapes=("dodeca", "cube"), comp_shapes=("hull", "prism5", "dodeca"),
        hero_style="dome", tor_style="classic", menhir_style="broad", arch_style="meadow",
        ledge_side=-1, shelf_side=-1,
    ),
    "AutumnWoodland": Kit(
        "AutumnWoodland", cap="moss", grass="grass", patch="moss",
        leaves=("leaf_gold", "leaf_orange", "leaf_crimson"), flower=None,
        pebble_shapes=("cube", "prism4", "hull", "prism5"),
        small_shapes=("cube", "prism4", "hull", "dodeca"),
        boulder_shapes=("prism5", "cube", "hull", "icosa"),
        split_shapes=("cube", "prism5"), comp_shapes=("prism4", "hull", "cube"),
        hero_style="slab", tor_style="perched", menhir_style="slab", arch_style="autumn",
        ledge_side=1, shelf_side=1,
    ),
    "BorealTaiga": Kit(
        "BorealTaiga", cap="moss", grass="grass", patch="lichen",
        pebble_shapes=("prism5", "prism4", "hull", "cube"),
        small_shapes=("prism5", "hull", "cube", "prism4"),
        boulder_shapes=("prism6", "prism5", "cube", "hull"),
        split_shapes=("prism5", "cube"), comp_shapes=("prism5", "hull", "cube"),
        hero_style="escarpment", tor_style="double_crown", menhir_style="stepped", arch_style="taiga",
        ledge_side=1, shelf_side=1,
    ),
    "SnowyAlpine": Kit(
        "SnowyAlpine", cap="snow", grass="grass", patch="lichen",
        pebble_shapes=("prism4", "prism5", "cube", "hull"),
        small_shapes=("prism4", "prism5", "cube", "hull"),
        boulder_shapes=("prism5", "prism4", "cube", "dodeca"),
        split_shapes=("prism5", "cube"), comp_shapes=("prism4", "prism5", "hull"),
        hero_style="twin_peak", tor_style="stepped", menhir_style="crag", arch_style="alpine",
        ledge_side=1, shelf_side=1,
    ),
    "GloamfenMarsh": Kit(
        "GloamfenMarsh", cap="moss", grass="grass", patch="moss",
        pebble_shapes=("cube", "prism5", "hull", "prism4"),
        small_shapes=("cube", "prism5", "hull", "dodeca"),
        boulder_shapes=("cube", "hull", "dodeca", "prism5"),
        split_shapes=("dodeca", "cube"), comp_shapes=("hull", "dodeca", "cube"),
        hero_style="bluff", tor_style="lean", menhir_style="leaning", arch_style="marsh",
        ledge_side=-1, shelf_side=1,
    ),
    "SunlitSavanna": Kit(
        "SunlitSavanna", cap="moss", grass="grass", patch="moss",
        pebble_shapes=("cube", "prism4", "hull", "prism5"),
        small_shapes=("cube", "prism4", "dodeca", "hull"),
        boulder_shapes=("prism4", "dodeca", "prism5", "hull"),
        split_shapes=("prism4", "dodeca"), comp_shapes=("prism4", "hull", "dodeca"),
        hero_style="boss", tor_style="kopje", menhir_style="shard", arch_style="savanna",
        ledge_side=-1, shelf_side=-1,
    ),
    "SunbakedDesert": Kit(
        "SunbakedDesert", cap="moss", grass="grass", patch="moss", dust=True,
        strata_pat=(0, -1, 0, 1, 0),
        pebble_shapes=("prism4", "cube", "prism5", "hull"),
        small_shapes=("prism4", "cube", "prism5", "hull"),
        boulder_shapes=("cube", "prism4", "prism5", "hull"),
        split_shapes=("cube", "prism5"), comp_shapes=("prism4", "prism5", "hull"),
        hero_style="butte", tor_style="stepped", menhir_style="shard", arch_style="desert",
        ledge_side=-1, shelf_side=-1,
    ),
    "Rainforest": Kit(
        "Rainforest", cap="moss", grass="grass", patch="moss",
        pebble_shapes=("hull", "dodeca", "prism5", "prism4"),
        small_shapes=("hull", "dodeca", "prism5", "cube"),
        boulder_shapes=("dodeca", "hull", "prism6", "prism5"),
        split_shapes=("dodeca", "cube"), comp_shapes=("dodeca", "hull", "prism5"),
        hero_style="boss", tor_style="karst_tor", menhir_style="broad", arch_style="rainforest",
        ledge_side=1, shelf_side=1,
    ),
    "HighlandRock": Kit(
        "HighlandRock", cap="lichen", grass="grass", patch="lichen",
        pebble_shapes=("cube", "prism5", "prism4", "hull"),
        small_shapes=("cube", "prism5", "icosa", "hull"),
        boulder_shapes=("cube", "prism5", "icosa", "hull"),
        split_shapes=("cube", "prism5"), comp_shapes=("cube", "prism5", "hull"),
        hero_style="slab", tor_style="cube_tor", menhir_style="notched", arch_style="landmark",
        ledge_side=1, shelf_side=1,
    ),
    "Coastal": Kit(
        "Coastal", cap="moss", grass="grass", patch="barnacle",
        leaves=("kelp",),
        pebble_shapes=("hull", "dodeca", "prism7", "prism5"),
        small_shapes=("hull", "dodeca", "cube", "prism5"),
        boulder_shapes=("dodeca", "hull", "prism6", "cube"),
        split_shapes=("dodeca", "cube"), comp_shapes=("hull", "prism5", "dodeca"),
        hero_style="boss", tor_style="classic", menhir_style="diagonal", arch_style="coastal",
        ledge_side=1, shelf_side=1,
    ),
    "Special": Kit("Special", cap="moss", grass="grass", patch="moss"),
}

# convenience cap presets
def snow_cap(core: float = 0.2, drips: int = 3, **kw: Any) -> dict[str, Any]:
    return cap("snow", core=core, drips=drips, hi_frac=0.5, lip_frac=0.78, plateau=0.2, **kw)


def moss_cap(kit: Kit, core: float = 0.16, drips: int = 2, **kw: Any) -> dict[str, Any]:
    return cap(kit.cap, core=core, drips=drips, **kw)


# ---------------------------------------------------------------------------
# recipe builders (normalized) -- return (pieces, ops)
# ---------------------------------------------------------------------------
def base_grass(kit: Kit, left: float = -0.36, right: float = 0.36, blades: int = 4,
               h: float = 0.14, spread: int = 2, both: bool = True) -> list[dict]:
    ops = [grass_op(kit, left, 0.0, blades, h, spread, lean=-0.5)]
    if both:
        ops.append(grass_op(kit, right, 0.0, blades, h, spread, lean=0.6))
    return ops


def rec_pebbles(rng: np.random.Generator, kit: Kit, layout: str = "pair",
                cap_main: Optional[dict] = None, extra_ops: Sequence[dict] = ()) -> tuple[list[dict], list[dict]]:
    ops: list[dict] = []
    pieces: list[dict] = []
    pshapes = tuple(kit.pebble_shapes)
    if layout == "pair":
        side = 1 if rng.random() < 0.5 else -1
        kb = str(rng.choice(pshapes))
        ks = str(rng.choice(pshapes))
        main = P(0.62, 0.92, kb, dx=-0.13 * side, yaw=float(rng.uniform(-0.45, 0.45)), jitter=0.12, ramp="base")
        if cap_main:
            main["cap"] = cap_main
        pieces = [
            main,
            P(0.44, 0.64, ks, dx=0.27 * side, yaw=float(rng.uniform(-0.45, 0.45)), jitter=0.10,
              ramp="alt", sep=True),
        ]
        if not cap_main:
            ops += base_grass(kit, -0.30 * side, 0.30 * side, blades=3, h=0.18, spread=1, both=rng.random() < 0.6)
    elif layout == "triple":
        kc = str(rng.choice(pshapes))
        kl = str(rng.choice(pshapes))
        kr = str(rng.choice(pshapes))
        main3 = P(0.48, 0.86, kc, dx=0.06, dy=-0.02, yaw=float(rng.uniform(-0.4, 0.4)),
                  jitter=0.12, ramp="base")
        if cap_main:
            main3["cap"] = cap_main
        pieces = [
            main3,
            P(0.38, 0.60, kl, dx=-0.29, yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.10, ramp="alt", sep=True),
            P(0.36, 0.54, kr, dx=0.31, yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.09, ramp="base", sep=True,
              top_scale=0.84 if kr in ("cube", "prism4") else None),
        ]
        ops += base_grass(kit, -0.28, 0.34, blades=3, h=0.17, spread=1, both=rng.random() < 0.5)
    elif layout == "heap":
        kinds = [pshapes[i % len(pshapes)] for i in range(6)]
        stones = [
            (0.07, -0.03, 0.46, 0.92, 0, "base"),
            (-0.31, 0.0, 0.34, 0.60, 1, "alt"),
            (0.35, 0.0, 0.34, 0.62, 2, "alt"),
            (-0.12, 0.0, 0.30, 0.46, 3, "base"),
            (0.18, 0.0, 0.30, 0.44, 4, "dark"),
        ]
        for i, (dx, dy, w, h, ki, rp) in enumerate(stones):
            pc = P(w, h, kinds[ki], dx=dx + float(rng.uniform(-0.02, 0.02)), dy=dy,
                   yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.11, ramp=rp, sep=True if i >= 2 else None)
            if cap_main and i == 0:
                pc["cap"] = cap_main
            pieces.append(pc)
        ops += base_grass(kit, -0.38, 0.38, blades=3, h=0.15, spread=2, both=False)
    elif layout == "big_small":
        side = 1 if rng.random() < 0.5 else -1
        k_big = str(rng.choice(pshapes))
        k_mid = str(rng.choice(pshapes))
        k_back = str(rng.choice(pshapes))
        main = P(0.66, 0.94, k_big, dx=-0.10 * side, yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.12, ramp="base")
        if cap_main:
            main["cap"] = cap_main
        pieces = [
            main,
            P(0.40, 0.58, k_mid, dx=0.30 * side, yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.09, ramp="alt",
              sep=True, top_scale=0.82 if k_mid in ("cube", "prism4") else None),
            P(0.26, 0.34, k_back, dx=-0.36 * side, yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.12, ramp="alt"),
        ]
        # front tiny pebble
        pieces.append(P(0.24, 0.32, str(rng.choice(pshapes)), dx=0.02 * side,
                        yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.1, ramp="base", sep=True))
        ops += base_grass(kit, -0.42, 0.42, blades=3, h=0.16, spread=2, both=True)
    else:
        raise ValueError(layout)
    return pieces, ops + list(extra_ops)


def rec_small(rng: np.random.Generator, kit: Kit, *, kind: Optional[str] = None, cap_main: Optional[dict] = None,
              crack: bool = False, patch: bool = False, comp: bool = True, stepping: bool = False,
              extra_ops: Sequence[dict] = (), ramp: str = "base", carve: Optional[dict] = None,
              top_scale: Optional[float] = None, leaves: bool = False,
              strata_spec: Optional[dict] = None) -> tuple[list[dict], list[dict]]:
    pieces: list[dict] = []
    ops: list[dict] = []
    if kind is None:
        kind = "cube" if stepping else str(rng.choice(tuple(kit.small_shapes)))
    side = 1 if rng.random() < 0.5 else -1
    if stepping:
        main = P(0.92, 0.80, kind, dx=0.02, aspect=(float(rng.uniform(1.24, 1.42)), 0.82, float(rng.uniform(0.46, 0.56))),
                 top_scale=top_scale or float(rng.uniform(0.82, 0.93)),
                 yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.09, ramp=ramp, flat=True)
        if comp:
            pieces.append(P(float(rng.uniform(0.24, 0.32)), 0.44, str(rng.choice(tuple(kit.small_shapes))),
                            dx=-0.34 * side, dy=0.0, ramp="alt", yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.12))
            main["sep"] = True
        main["dx"] = 0.08 * side if comp else 0.0
        main["w"] = 0.74 if comp else 0.94
        main["h"] = 0.9
        pieces.append(main)
        if cap_main:
            main["cap"] = cap_main
    elif comp:
        pieces.append(P(0.26, 0.44, str(rng.choice(tuple(kit.small_shapes))), dx=-0.36 * side, dy=0.0, ramp="alt",
                        yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.12))
        main = P(0.76, 0.97, kind, dx=0.07 * side, yaw=float(rng.uniform(-0.45, 0.45)), jitter=0.12, ramp=ramp,
                 sep=True, top_scale=top_scale)
        if cap_main:
            main["cap"] = cap_main
        if carve:
            main["carve"] = carve
        pieces.append(main)
    else:
        main = P(0.94, 0.97, kind, dx=0.0, yaw=float(rng.uniform(-0.45, 0.45)), jitter=0.12, ramp=ramp,
                 top_scale=top_scale)
        if cap_main:
            main["cap"] = cap_main
        if carve:
            main["carve"] = carve
        pieces.append(main)
    if strata_spec:
        main["strata"] = strata_spec
    cx = 0.07 * side if comp else 0.0
    if crack:
        ops.append(crack_op(kit, cx - 0.02 * side, -0.72, 0.42, branch=True))
    if patch:
        # moss / lichen only on the upward-facing top plane (never on the cliff face)
        ops.append(patch_op(kit, cx - 0.10 * side, -0.88, 0.14, 0.075, deep=False))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, cx, -0.84, 0.26, 0.10, count=5))
    if not stepping:
        ops += base_grass(kit, -0.40 if comp else -0.34, 0.36 if comp else 0.34, blades=4, h=0.17, spread=2)
    return pieces, ops + list(extra_ops)


def rec_boulder(rng: np.random.Generator, kit: Kit, *, kind: Optional[str] = None,
                aspect: Optional[tuple] = None, top_scale: Optional[float] = None, jitter: float = 0.10,
                yaw: Optional[float] = None, cap_main: Optional[dict] = None, crack: bool = True,
                patch: bool = False, comp: int = 1, leaves: bool = False, dust: bool = False,
                carve: Optional[dict] = None, strata_spec: Optional[dict] = None, ramp: str = "base",
                extra_ops: Sequence[dict] = (), grass: bool = True, comp_cap: Optional[dict] = None,
                vine: int = 0) -> tuple[list[dict], list[dict]]:
    pieces: list[dict] = []
    ops: list[dict] = []
    if kind is None:
        kind = str(rng.choice(tuple(kit.boulder_shapes)))
    c_kinds = tuple(kit.comp_shapes)
    side = 1 if rng.random() < 0.5 else -1
    if comp >= 2:
        pieces.append(P(0.26, 0.48, str(rng.choice(c_kinds)), dx=-0.37 * side, dy=-0.01, ramp="dark", sep=None,
                        yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.13))
        main_dx, main_w, main_h = 0.06 * side, 0.62, 0.94
    elif comp == 1:
        main_dx, main_w, main_h = -0.13 * side, 0.68, 0.98
    else:
        main_dx, main_w, main_h = 0.0, 0.96, 0.98
    if aspect is None:
        aspect = (float(rng.uniform(0.92, 1.1)), 0.84, float(rng.uniform(0.78, 0.92)))
    if top_scale is None and kind in ("cube", "prism4", "prism5", "prism6", "prism7"):
        top_scale = float(rng.uniform(0.72, 0.9))
    main = P(main_w, main_h, kind, dx=main_dx, aspect=aspect, top_scale=top_scale,
             yaw=yaw if yaw is not None else float(rng.uniform(-0.45, 0.45)),
             jitter=jitter + float(rng.uniform(-0.015, 0.02)), ramp=ramp, sep=bool(comp >= 1))
    if cap_main:
        main["cap"] = cap_main
    if carve:
        main["carve"] = carve
    if strata_spec:
        main["strata"] = strata_spec
    pieces.append(main)
    if comp >= 1:
        fc = P(0.32 if comp == 1 else 0.30, 0.44 if comp == 1 else 0.42, str(rng.choice(c_kinds)),
               dx=(0.34 if comp == 1 else 0.33) * side, dy=-0.02, ramp="alt", sep=True,
               yaw=float(rng.uniform(-0.45, 0.45)), jitter=0.12)
        if comp_cap:
            fc["cap"] = comp_cap
        pieces.append(fc)
    if crack:
        ops.append(crack_op(kit, main_dx - 0.07 * side, -0.68, 0.36, branch=rng.random() < 0.6))
    if patch and kit.patch:
        # only on the upward-facing top plane; stamp_patch nudges upward if needed
        ops.append(patch_op(kit, main_dx - 0.10 * side, -0.84, 0.15, 0.08, deep=False))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, main_dx, -0.86, main_w * 0.36, 0.12, count=int(rng.integers(5, 9))))
        ops.append(litter_op(kit, 0.0, -0.02, 0.38, 0.03, count=3))
    if dust:
        ops.append(dust_op(kit, main_dx, -0.84, 0.24, 0.10, count=5))
    if vine:
        for i in range(vine):
            vx = main_dx + (-0.22 + 0.22 * i + float(rng.uniform(-0.04, 0.04)))
            ops.append(vine_op(kit, vx, -0.82, 0.42, leaves=True))
    if grass:
        ops += base_grass(kit, (-0.42 if comp else -0.36), (0.40 if comp else 0.36), blades=4, h=0.15, spread=2)
        if side < 0 and comp:
            ops = base_grass(kit, -0.42, 0.40, blades=4, h=0.15, spread=2)
    return pieces, ops + list(extra_ops)


def rec_split(rng: np.random.Generator, kit: Kit, *, giant: bool = False,
              cap_main: Optional[dict] = None, patch: bool = False, leaves: bool = False,
              dust: bool = False, comps: Optional[int] = None, crack: bool = True, grass: bool = True,
              extra_ops: Sequence[dict] = (), ramp: str = "base", cleft_shift: float = 0.0,
              cap_small: Optional[bool] = None) -> tuple[list[dict], list[dict]]:
    """Split boulder built from TWO solid flat-bottomed halves around a deep dark cleft.

    Both halves stand squarely on the ground with their own stepped crag caps; a
    back wall shows through the jagged gap and wedge rubble sits at the cleft foot.
    """
    pieces: list[dict] = []
    ops: list[dict] = []
    if comps is None:
        comps = 2 if giant else 1
    c_kinds = tuple(kit.split_shapes)
    sgn = 1 if rng.random() < 0.5 else -1
    cx0 = 0.02 * sgn + cleft_shift
    # deep cleft back wall (drawn first; reads as shadowed crevice)
    pieces.append(P(0.40, 0.82 if giant else 0.80, "cube", dx=cx0, dy=0.0, aspect=(0.84, 0.84, 1.25),
                    top_scale=0.94, yaw=0.2 * sgn, jitter=0.05, ramp="dark", tone_bias=-1,
                    flat=True, bevel=False, sep=False))
    if comps >= 2:
        pieces.append(P(0.24, 0.46, str(rng.choice(c_kinds)), dx=cx0 - 0.40 * sgn, dy=0.0, ramp="dark",
                        yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.12))
    lh = 0.86
    rh = 0.68
    k_tall = str(rng.choice(c_kinds))
    k_short = str(rng.choice(c_kinds))
    k_crag = "prism4" if rng.random() < 0.5 else "cube"
    tall = P(0.46, lh, k_tall, dx=cx0 - 0.25 * sgn, dy=0.0,
             aspect=(float(rng.uniform(0.95, 1.1)), 0.84, 0.9),
             top_scale=float(rng.uniform(0.78, 0.88)) if k_tall in ("cube", "prism4", "prism5") else None,
             yaw=float(rng.uniform(-0.35, 0.35)), jitter=0.10, ramp=ramp, sep=True)
    if cap_main:
        tall["cap"] = cap_main
    pieces.append(tall)
    crag_t = P(0.28, 0.2, k_crag, dx=cx0 - 0.32 * sgn, dy=-0.62,
               aspect=(float(rng.uniform(1.0, 1.2)), 0.84, 0.78),
               top_scale=float(rng.uniform(0.72, 0.86)), yaw=float(rng.uniform(-0.4, 0.4)),
               jitter=0.11, ramp="base", sep=True)
    if cap_main:
        crag_t["cap"] = {**cap_main, "core": cap_main.get("core", 0.16) * 0.62,
                         "drips": max(1, int(cap_main.get("drips", 2)) - 1)}
    pieces.append(crag_t)
    short = P(0.40, rh, k_short, dx=cx0 + 0.27 * sgn, dy=0.0,
              aspect=(float(rng.uniform(0.95, 1.1)), 0.84, 0.86),
              top_scale=float(rng.uniform(0.78, 0.88)) if k_short in ("cube", "prism4", "prism5") else None,
              yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.10, ramp=ramp, sep=True)
    if cap_main and (cap_small if cap_small is not None else True):
        short["cap"] = {**cap_main, "core": cap_main.get("core", 0.16) * 0.8,
                        "drips": cap_main.get("drips", 2)}
    pieces.append(short)
    crag_s = P(0.30, 0.22, str(rng.choice(["prism4", "cube", "dodeca"])), dx=cx0 + 0.22 * sgn, dy=-0.42,
               aspect=(float(rng.uniform(1.0, 1.2)), 0.84, 0.82),
               top_scale=float(rng.uniform(0.72, 0.86)) if k_crag != "dodeca" else None,
               yaw=float(rng.uniform(-0.45, 0.45)), jitter=0.11, ramp="alt", sep=True)
    if cap_main:
        crag_s["cap"] = {**cap_main, "core": cap_main.get("core", 0.16) * 0.62,
                         "drips": max(1, int(cap_main.get("drips", 2)) - 1)}
    pieces.append(crag_s)
    # wedge rubble at the foot of the cleft + outer foot chips
    wedge = P(0.22, 0.24 if giant else 0.22, str(rng.choice(["prism4", "hull", "prism5"])),
              dx=cx0 + 0.025 * sgn, dy=0.0, ramp="base", sep=True,
              yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.12)
    pieces.append(wedge)
    if comps >= 1:
        pieces.append(P(0.24 if giant else 0.26, 0.28, str(rng.choice(c_kinds)),
                        dx=cx0 + 0.39 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.12))
    if comps >= 2:
        pieces.append(P(0.20, 0.24, str(rng.choice(c_kinds)), dx=cx0 - 0.40 * sgn, dy=0.0,
                        ramp="base", sep=True, yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.12))
    if crack:
        ops.append(crack_op(kit, cx0 - 0.27 * sgn, -0.62, 0.36, branch=True, wide=giant))
        ops.append(crack_op(kit, cx0 + 0.30 * sgn, -0.52, 0.26, branch=False))
    if patch and kit.patch:
        ops.append(patch_op(kit, cx0 - 0.26 * sgn, -0.82, 0.13, 0.07, deep=False))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, cx0 - 0.04 * sgn, -0.86, 0.32, 0.11, count=7))
        ops.append(litter_op(kit, 0.0, -0.02, 0.40, 0.03, count=3))
    if dust:
        ops.append(dust_op(kit, cx0, -0.84, 0.30, 0.10, count=6))
    if grass:
        ops += base_grass(kit, -0.46, 0.46, blades=4, h=0.14, spread=2)
    return pieces, ops + list(extra_ops)


def rec_ledges(rng: np.random.Generator, kit: Kit, *, tiers: int = 2, cap_main: Optional[dict] = None,
               shelf: bool = False, strata_pat: Optional[Sequence[int]] = None, moss_bed: bool = False,
               comp: bool = True, crack: bool = True, leaves: bool = False, dust: bool = False,
               ramp0: str = "base", extra_ops: Sequence[dict] = (), patch: bool = False,
               side: Optional[int] = None) -> tuple[list[dict], list[dict]]:
    pieces: list[dict] = []
    ops: list[dict] = []
    pat = tuple(strata_pat or kit.strata_pat)
    sd = int(side if side is not None else (kit.shelf_side if shelf else kit.ledge_side))
    if rng.random() < 0.35:
        sd = -sd
    inv = tuple(-x for x in pat)
    c_kinds = tuple(kit.comp_shapes)
    top_y = -0.92
    if shelf:
        base = P(0.90, 0.6, "slab", dx=0.02 * sd, aspect=(float(rng.uniform(1.3, 1.46)), 0.84, 0.5),
                 top_scale=float(rng.uniform(0.84, 0.92)), yaw=float(rng.uniform(0.16, 0.4)) * sd,
                 jitter=0.08, ramp=ramp0, strata=strata(0.22, pat, fy0=0.5))
        up = P(float(rng.uniform(0.52, 0.64)), 0.46, "slab", dx=-0.10 * sd, dy=-0.38,
               aspect=(1.34, 0.84, float(rng.uniform(0.48, 0.6))), top_scale=float(rng.uniform(0.82, 0.9)),
               yaw=float(rng.uniform(-0.35, -0.15)) * sd, jitter=0.08, ramp="alt", sep=True,
               strata=strata(0.24, inv, fy0=0.5))
        side_pc = P(0.34, 0.46, str(rng.choice(c_kinds)), dx=0.37 * sd, dy=0.0, ramp="base", sep=True,
                    yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.12)
        pieces = [base, side_pc, up]
        if cap_main:
            base["cap"] = {**cap_main, "core": cap_main.get("core", 0.16) * 0.85}
            up["cap"] = {**cap_main, "core": cap_main.get("core", 0.16) * 0.72,
                         "drips": max(1, int(cap_main.get("drips", 2)) - 1)}
        tx, top_y = -0.10 * sd, -0.88
    elif moss_bed:
        s1 = P(0.60, 0.72, "slab", dx=-0.19 * sd, aspect=(1.3, 0.84, 0.54), top_scale=0.86,
               yaw=float(rng.uniform(0.15, 0.4)) * sd, jitter=0.08, ramp=ramp0, strata=strata(0.24, pat, fy0=0.5))
        s2 = P(0.52, 0.52, "slab", dx=0.22 * sd, dy=0.0, aspect=(1.3, 0.84, 0.52), top_scale=0.85,
               yaw=float(rng.uniform(-0.4, -0.1)) * sd, jitter=0.08, ramp="alt", sep=True,
               strata=strata(0.24, inv, fy0=0.5))
        s3 = P(0.32, 0.54, "dodeca" if rng.random() < 0.5 else "hull", dx=0.04 * sd, dy=-0.44,
               aspect=(1.2, 0.84, 0.8), jitter=0.11, ramp="base", sep=True,
               yaw=float(rng.uniform(-0.4, 0.4)))
        pieces = [s1, s2, s3]
        if cap_main:
            s1["cap"] = cap_main
            s3["cap"] = {**cap_main, "core": cap_main.get("core", 0.16) * 0.8}
        tx, top_y = 0.04 * sd, -0.92
    else:
        aspect0 = (float(rng.uniform(1.3, 1.46)), 0.84, 0.52)
        base = P(0.94, 0.56, "slab", dx=0.0, aspect=aspect0, top_scale=0.86,
                 yaw=float(rng.uniform(0.2, 0.38)) * sd, jitter=0.08, ramp=ramp0,
                 strata=strata(0.24, pat, fy0=0.52))
        pieces = [base]
        if tiers >= 3:
            up = P(0.62, 0.48, "slab", dx=-0.08 * sd, dy=-0.34, aspect=(1.3, 0.84, 0.56), top_scale=0.86,
                   yaw=float(rng.uniform(-0.36, -0.14)) * sd, jitter=0.08, ramp="alt", sep=True,
                   strata=strata(0.26, inv, fy0=0.52))
        else:
            up = P(0.62, 0.50, "slab", dx=-0.10 * sd, dy=-0.36, aspect=(1.3, 0.84, 0.56), top_scale=0.86,
                   yaw=float(rng.uniform(-0.36, -0.14)) * sd, jitter=0.08, ramp="alt", sep=True,
                   strata=strata(0.26, inv, fy0=0.52))
        pieces.append(up)
        top_piece = up
        top_y = -0.90 if tiers < 3 else -0.84
        if tiers >= 3:
            up2 = P(0.40, 0.34, "slab", dx=0.11 * sd, dy=-0.58, aspect=(1.26, 0.84, 0.56),
                    top_scale=0.84, yaw=float(rng.uniform(-0.3, 0.3)) * sd, jitter=0.08, ramp="base",
                    sep=True, strata=strata(0.28, pat, fy0=0.55))
            pieces.append(up2)
            top_piece = up2
            top_y = -0.94
        if tiers >= 4:
            up3 = P(0.28, 0.22, "prism4" if rng.random() < 0.5 else "slab", dx=-0.12 * sd, dy=-0.70,
                    aspect=(1.1, 0.84, 0.72), top_scale=0.8, yaw=float(rng.uniform(-0.4, 0.4)) * sd,
                    jitter=0.09, ramp="alt", sep=True)
            pieces.append(up3)
            top_piece = up3
            top_y = -0.96
        if comp:
            pieces.append(P(0.34, 0.44, str(rng.choice(c_kinds)), dx=0.38 * sd, dy=0.0, ramp="base", sep=True,
                            yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.12))
        if cap_main:
            top_piece["cap"] = cap_main
        tx = float(top_piece.get("dx", 0.0))
    if crack:
        ops.append(crack_op(kit, tx - 0.15 * sd, top_y + 0.12, 0.22, branch=True))
        ops.append(crack_op(kit, 0.08 * sd, -0.2, 0.18, branch=False))
    if patch and kit.patch:
        ops.append(patch_op(kit, tx + 0.12 * sd, top_y + 0.10, 0.13, 0.06, deep=False))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, tx, top_y + 0.12, 0.26, 0.12, count=6))
        ops.append(litter_op(kit, 0.18 * sd, -0.02, 0.30, 0.03, count=3))
    if dust:
        ops.append(dust_op(kit, tx, top_y + 0.10, 0.28, 0.12, count=8))
    ops += base_grass(kit, -0.44, 0.44, blades=4, h=0.13, spread=3)
    return pieces, ops + list(extra_ops)


def rec_spire(rng: np.random.Generator, kit: Kit, style: str = "stacked",
              cap_main: Optional[dict] = None, *, crack: bool = True, patch: bool = False,
              grass: bool = True, extra_ops: Sequence[dict] = (), strata_pat: Optional[Sequence[int]] = None,
              snow_ledges: bool = False, vines: int = 0, dust: bool = False,
              leaves: bool = False, base_comp: bool = True, notch: bool = False,
              yaw: Optional[float] = None) -> tuple[list[dict], list[dict]]:
    """Stacked spires: 'stacked' obelisk, 'hoodoo', 'karst' tower, 'crag', 'sea_stack'."""
    if style == "menhir":
        return rec_menhir(rng, kit, cap_main=cap_main, crack=crack, patch=patch, grass=grass,
                          extra_ops=extra_ops, dust=dust, leaves=leaves)
    pieces: list[dict] = []
    ops: list[dict] = []
    pat = tuple(strata_pat or kit.strata_pat)
    inv = tuple(-x for x in pat)
    sgn = 1 if rng.random() < 0.5 else -1
    tx, ty = 0.0, -0.76
    if style == "stacked":
        pieces.append(P(0.92, 0.26, "cube", dx=0.0, dy=0.0, aspect=(1.2, 0.84, 0.62), top_scale=0.86,
                        yaw=float(rng.uniform(0.15, 0.35)) * sgn, jitter=0.08, ramp="alt",
                        strata=strata(0.2, pat, fy0=0.5)))
        shaft = P(0.64, 0.46, str(rng.choice(["prism5", "prism4", "prism6"])), dx=-0.05 * sgn, dy=-0.20,
                  aspect=(1.0, 0.84, 1.45), top_scale=float(rng.uniform(0.66, 0.78)),
                  yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.09, ramp="base", sep=True,
                  strata=strata(0.18, pat, fy0=0.4))
        pieces.append(shaft)
        crown = P(0.48, 0.36, "prism4" if rng.random() < 0.5 else "prism5", dx=0.08 * sgn, dy=-0.62,
                  aspect=(1.0, 0.84, 1.2), top_scale=float(rng.uniform(0.45, 0.58)),
                  yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.09, ramp="alt", sep=True,
                  lean=float(rng.uniform(-0.07, 0.07)), top_shift=(0.08 * sgn, 0.0))
        if cap_main:
            crown["cap"] = cap_main
        pieces.append(crown)
        base_comp = True
        base_side = -sgn
        tx, ty = 0.08 * sgn, -0.82
    elif style == "hoodoo":
        pieces.append(P(0.94, 0.22, "cube", dx=0.0, dy=0.0, aspect=(1.25, 0.84, 0.6), top_scale=0.84,
                        yaw=float(rng.uniform(0.12, 0.36)) * sgn, jitter=0.08, ramp="alt",
                        strata=strata(0.2, pat, fy0=0.52)))
        neck = P(0.42, 0.50, "prism5" if rng.random() < 0.6 else "prism4", dx=float(rng.uniform(-0.04, 0.05)) * sgn,
                 dy=-0.14, aspect=(1.0, 0.84, 1.5), top_scale=float(rng.uniform(0.74, 0.88)),
                 yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.085, ramp="base", sep=True,
                 strata=strata(0.18, pat, fy0=0.35))
        pieces.append(neck)
        caprock = P(float(rng.uniform(0.74, 0.88)), 0.22, "cube" if rng.random() < 0.6 else "prism5",
                    dx=float(rng.uniform(-0.05, 0.05)) * sgn, dy=-0.60, aspect=(1.3, 0.84, 0.56),
                    top_scale=0.86, yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.08, ramp="base", sep=True,
                    strata=strata(0.2, pat, fy0=0.5))
        pieces.append(caprock)
        tip = P(0.42, 0.20, "dodeca" if rng.random() < 0.6 else "hull", dx=float(rng.uniform(-0.06, 0.08)) * sgn,
                dy=-0.76, aspect=(1.15, 0.84, 0.9), yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.11,
                ramp="alt", sep=True)
        if cap_main:
            tip["cap"] = cap_main
        pieces.append(tip)
        base_comp = False
        base_side = 1
        tx, ty = 0.0, -0.82
    elif style == "karst":
        pieces.append(P(0.94, 0.24, "hull", dx=0.0, dy=0.0, yaw=float(rng.uniform(-0.3, 0.3)), jitter=0.11,
                        ramp="dark", aspect=(1.15, 0.86, 0.9)))
        mid = P(0.72, 0.42, "prism6" if rng.random() < 0.5 else "prism5", dx=-0.05 * sgn, dy=-0.15,
                aspect=(1.0, 0.86, 1.25), top_scale=0.84, yaw=float(rng.uniform(-0.5, -0.1)),
                jitter=0.11, ramp="base", sep=True, rng_side=0.08, strata=strata(0.2, pat, fy0=0.4))
        if cap_main:
            mid["cap"] = {**cap_main, "core": cap_main.get("core", 0.16) * 0.5}
        pieces.append(mid)
        top = P(0.62, 0.42, "prism5" if rng.random() < 0.6 else "prism4", dx=float(rng.uniform(0.02, 0.10)) * sgn,
                dy=-0.56, aspect=(1.0, 0.86, 1.15), top_scale=0.62, yaw=float(rng.uniform(-0.6, -0.1)),
                jitter=0.11, ramp="alt", sep=True, lean=float(rng.uniform(-0.07, 0.07)), rng_side=0.08)
        if cap_main:
            top["cap"] = cap_main
        pieces.append(top)
        base_comp = True
        base_side = sgn
        tx, ty = 0.06 * sgn, -0.78
    elif style == "crag":
        pieces.append(P(0.96, 0.22, "cube", dx=0.0, dy=0.0, aspect=(1.22, 0.84, 0.6), top_scale=0.84,
                        yaw=float(rng.uniform(0.12, 0.36)) * sgn, jitter=0.085, ramp="alt"))
        lower = P(0.72, 0.44, "prism5" if rng.random() < 0.6 else "prism4", dx=-0.06 * sgn, dy=-0.12,
                  aspect=(1.0, 0.86, 1.25), top_scale=float(rng.uniform(0.66, 0.78)),
                  yaw=float(rng.uniform(-0.45, 0.2)), jitter=0.095, ramp="base", sep=True, rng_side=0.04)
        if snow_ledges and cap_main:
            lower["cap"] = {**cap_main, "core": cap_main.get("core", 0.2) * 0.6, "drips": 2}
        pieces.append(lower)
        upper = P(0.52, 0.44, "prism4" if rng.random() < 0.6 else "prism5", dx=float(rng.uniform(0.02, 0.10)) * sgn,
                  dy=-0.52, aspect=(1.0, 0.86, 1.15), top_scale=float(rng.uniform(0.42, 0.56)),
                  yaw=float(rng.uniform(0.2, 0.8)), jitter=0.095, ramp="alt", sep=True,
                  lean=float(rng.uniform(-0.09, 0.09)), top_shift=(0.06 * sgn, 0.0))
        if cap_main:
            upper["cap"] = cap_main
        pieces.append(upper)
        base_comp = False
        base_side = 1
        tx, ty = 0.07 * sgn, -0.80
    elif style == "sea_stack":
        pieces.append(P(0.94, 0.2, "cube", dx=0.0, dy=0.0, aspect=(1.22, 0.84, 0.58), top_scale=0.84,
                        yaw=float(rng.uniform(0.12, 0.34)) * sgn, jitter=0.09, ramp="alt", sep=True,
                        strata=strata(0.2, pat, fy0=0.52)))
        lower = P(0.66, 0.50, "prism5" if rng.random() < 0.6 else "prism6", dx=-0.04 * sgn, dy=-0.12,
                  aspect=(1.0, 0.86, 1.3), top_scale=float(rng.uniform(0.66, 0.78)),
                  yaw=float(rng.uniform(-0.4, 0.3)), jitter=0.09, ramp="base", sep=True, rng_side=0.05,
                  strata=strata(0.17, pat, fy0=0.35))
        pieces.append(lower)
        upper = P(0.42, 0.40, "prism4" if rng.random() < 0.5 else "prism5", dx=float(rng.uniform(0.0, 0.08)) * sgn,
                  dy=-0.58, aspect=(1.0, 0.86, 1.2), top_scale=0.52, yaw=float(rng.uniform(0.2, 0.7)),
                  jitter=0.09, ramp="alt", sep=True, lean=float(rng.uniform(-0.08, 0.08)))
        if cap_main:
            upper["cap"] = cap_main
        pieces.append(upper)
        base_comp = False
        base_side = 1
        tx, ty = 0.04 * sgn, -0.78
    else:
        raise ValueError(style)
    if base_comp:
        pieces.append(P(0.28, 0.34, str(rng.choice(tuple(kit.comp_shapes))), dx=0.35 * base_side, dy=0.0,
                        ramp="alt", sep=True, yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.12))
    if crack:
        ops.append(crack_op(kit, tx - 0.10 * sgn, ty + 0.20, 0.32, branch=rng.random() < 0.5, wide=True))
    if patch and kit.patch:
        ops.append(patch_op(kit, tx - 0.03 * sgn, ty + 0.12, 0.11, 0.055, deep=False))
    if dust:
        ops.append(dust_op(kit, tx, ty + 0.14, 0.20, 0.12, count=6))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, tx, ty + 0.14, 0.22, 0.12, count=5))
    for i in range(vines):
        vx = tx + (-0.24 + 0.17 * i + float(rng.uniform(-0.03, 0.03))) * sgn
        ops.append(vine_op(kit, vx, ty - 0.08, 0.46, leaves=True))
    if grass:
        ops += base_grass(kit, -0.42, 0.42, blades=4, h=0.13, spread=2)
    return pieces, ops + list(extra_ops)


def rec_menhir(rng: np.random.Generator, kit: Kit, variant: Optional[str] = None,
               cap_main: Optional[dict] = None, *, crack: bool = True, patch: bool = False,
               grass: bool = True, extra_ops: Sequence[dict] = (), dust: bool = False,
               leaves: bool = False, notch: Optional[bool] = None) -> tuple[list[dict], list[dict]]:
    """Standing stones with biome-specific silhouettes: flat-topped, slab, diagonal-cut,
    notched shoulder, stepped obelisk, tapering shard, leaning stone, twin crag."""
    variant = variant or kit.menhir_style
    pieces: list[dict] = []
    ops: list[dict] = []
    sgn = 1 if rng.random() < 0.5 else -1
    c_kinds = tuple(kit.comp_shapes)
    shaft_dx = 0.03 * sgn
    # low backing rock on the far side
    pieces.append(P(0.40, 0.30, str(rng.choice(c_kinds)), dx=-0.28 * sgn, dy=0.0, ramp="alt", sep=None,
                    yaw=float(rng.uniform(-0.45, 0.45)) * sgn, jitter=0.12))
    top_ref = -0.92
    shaft: dict[str, Any]
    if variant == "broad":
        shaft = P(0.78, 0.92, "cube", dx=shaft_dx, aspect=(0.98, 0.74, 1.35),
                  top_scale=float(rng.uniform(0.82, 0.9)), yaw=0.18 * sgn, jitter=0.08, ramp="base", sep=True)
    elif variant == "slab":
        shaft = P(0.70, 0.94, "cube", dx=shaft_dx, aspect=(0.76, 0.72, 1.5), top_scale=0.9,
                  top_shift=(0.06 * sgn, 0.0), yaw=0.14 * sgn, jitter=0.07, ramp="base", sep=True,
                  lean=0.04 * sgn)
        shaft["carve"] = {"fx": 0.34 if sgn > 0 else 0.66, "fy0": 0.03, "fy1": 0.16,
                          "top_w": 0.18, "bottom_w": 0.05, "wob": 0.45}
    elif variant == "notched":
        shaft = P(0.70, 0.92, "cube", dx=shaft_dx, aspect=(0.86, 0.74, 1.5), top_scale=0.84,
                  yaw=0.16 * sgn, jitter=0.075, ramp="base", sep=True)
        shaft["carve"] = {"fx": 0.34 if sgn > 0 else 0.66, "fy0": 0.05, "fy1": 0.32,
                          "top_w": 0.22, "bottom_w": 0.04, "wob": 0.55}
    elif variant == "stepped":
        lower = P(0.76, 0.62, "cube", dx=shaft_dx, dy=0.0, aspect=(0.92, 0.74, 1.15), top_scale=0.86,
                  yaw=0.14 * sgn, jitter=0.075, ramp="base", sep=True)
        pieces.append(lower)
        shaft = P(0.56, 0.38, "prism4" if rng.random() < 0.5 else "cube", dx=shaft_dx + 0.04 * sgn,
                  dy=-0.66, aspect=(0.84, 0.74, 1.1), top_scale=float(rng.uniform(0.76, 0.86)),
                  yaw=float(rng.uniform(-0.3, 0.3)), jitter=0.08, ramp="alt", sep=True)
        top_ref = -1.0
    elif variant == "shard":
        pieces.append(P(0.30, 0.52, "prism5", dx=-0.29 * sgn, dy=0.0, aspect=(0.9, 0.78, 1.5),
                        top_scale=0.38, lean=-0.1 * sgn, yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.09,
                        ramp="alt", sep=True))
        shaft = P(0.64, 0.94, "prism5" if rng.random() < 0.5 else "prism4", dx=shaft_dx + 0.06 * sgn,
                  aspect=(0.92, 0.78, 1.7), top_scale=float(rng.uniform(0.36, 0.46)), yaw=0.28 * sgn,
                  jitter=0.09, ramp="base", sep=True, lean=0.05 * sgn)
    elif variant == "leaning":
        shaft = P(0.62, 0.92, "prism5", dx=shaft_dx, aspect=(0.9, 0.78, 1.65),
                  top_scale=float(rng.uniform(0.5, 0.62)), yaw=0.22 * sgn, jitter=0.09, ramp="base",
                  sep=True, lean=0.16 * sgn)
    elif variant == "crag":
        pieces.append(P(0.32, 0.54, "prism5", dx=-0.30 * sgn, dy=0.0, aspect=(0.9, 0.78, 1.5),
                        top_scale=0.4, yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.095, ramp="alt",
                        sep=True, lean=-0.06 * sgn))
        shaft = P(0.64, 0.92, "prism4", dx=shaft_dx, aspect=(0.88, 0.78, 1.55),
                  top_scale=float(rng.uniform(0.42, 0.54)), yaw=0.3 * sgn, jitter=0.10, ramp="base",
                  sep=True, lean=0.05 * sgn)
    elif variant == "diagonal":
        shaft = P(0.68, 0.94, "prism5", dx=shaft_dx, aspect=(0.86, 0.76, 1.6), top_scale=0.72,
                  top_shift=(0.22 * sgn, 0.0), yaw=0.2 * sgn, jitter=0.08, ramp="base", sep=True,
                  lean=0.04 * sgn)
    else:
        raise ValueError(f"unknown menhir variant {variant!r}")
    if notch and "carve" not in shaft:
        shaft["carve"] = {"fx": 0.34 if sgn > 0 else 0.66, "fy0": 0.05, "fy1": 0.3,
                          "top_w": 0.2, "bottom_w": 0.04, "wob": 0.5}
    if cap_main:
        shaft["cap"] = cap_main
    pieces.append(shaft)
    # front-side foot chunk on the opposite side
    pieces.append(P(0.30, 0.34, str(rng.choice(c_kinds)), dx=0.34 * sgn, dy=0.0, ramp="base", sep=True,
                    yaw=float(rng.uniform(-0.5, 0.5)), jitter=0.12))
    if crack:
        ops.append(crack_op(kit, shaft_dx - 0.05 * sgn, -0.6, 0.34, branch=rng.random() < 0.6))
    if patch and kit.patch:
        ops.append(patch_op(kit, shaft_dx - 0.04 * sgn, top_ref + 0.10, 0.12, 0.06, deep=False))
    if dust:
        ops.append(dust_op(kit, shaft_dx, top_ref + 0.1, 0.2, 0.08, count=5))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, shaft_dx, top_ref + 0.12, 0.22, 0.1, count=5))
    if grass:
        ops += base_grass(kit, -0.4, 0.4, blades=4, h=0.14, spread=2)
    return pieces, ops + list(extra_ops)


ARCH_STYLES: dict[str, dict[str, Any]] = {
    "classic": dict(gw=0.16, lw=(0.30, 0.28), lh=(0.58, 0.56), ring=0.28, crown_w=0.5, crown_h=0.14,
                    crown_dx=0.02, cap_s=0.9, vine=1, key_w=0.24),
    "meadow": dict(gw=0.165, lw=(0.32, 0.30), lh=(0.60, 0.58), ring=0.30, crown_w=0.64, crown_h=0.16,
                   crown_dx=-0.02, cap_s=1.0, vine=2, key_w=0.26),
    "autumn": dict(gw=0.16, lw=(0.30, 0.29), lh=(0.58, 0.56), ring=0.29, crown_w=0.58, crown_h=0.15,
                   crown_dx=0.04, cap_s=0.9, vine=1, key_w=0.25),
    "taiga": dict(gw=0.155, lw=(0.31, 0.28), lh=(0.58, 0.55), ring=0.29, crown_w=0.58, crown_h=0.15,
                  crown_dx=-0.03, cap_s=0.95, vine=1, key_w=0.25),
    "alpine": dict(gw=0.155, lw=(0.32, 0.28), lh=(0.58, 0.54), ring=0.30, crown_w=0.56, crown_h=0.15,
                   crown_dx=0.03, cap_s=1.0, vine=0, key_w=0.25),
    "marsh": dict(gw=0.145, lw=(0.30, 0.27), lh=(0.52, 0.50), ring=0.29, crown_w=0.66, crown_h=0.18,
                  crown_dx=0.02, cap_s=1.2, vine=4, key_w=0.24),
    "savanna": dict(gw=0.16, lw=(0.31, 0.28), lh=(0.58, 0.56), ring=0.28, crown_w=0.56, crown_h=0.15,
                    crown_dx=-0.02, cap_s=0.75, vine=0, key_w=0.24),
    "desert": dict(gw=0.18, lw=(0.28, 0.26), lh=(0.60, 0.56), ring=0.25, crown_w=0.52, crown_h=0.12,
                   crown_dx=0.04, cap_s=0.0, vine=0, key_w=0.21, thin=True),
    "rainforest": dict(gw=0.145, lw=(0.36, 0.33), lh=(0.58, 0.56), ring=0.33, crown_w=0.62, crown_h=0.18,
                       crown_dx=0.0, cap_s=1.15, vine=4, key_w=0.28),
    "coastal": dict(gw=0.17, lw=(0.35, 0.25), lh=(0.60, 0.52), ring=0.28, crown_w=0.54, crown_h=0.13,
                    crown_dx=0.05, cap_s=0.0, vine=0, key_w=0.24, barnacles=True),
    "landmark": dict(gw=0.15, lw=(0.31, 0.29), lh=(0.60, 0.58), ring=0.30, crown_w=0.58, crown_h=0.16,
                     crown_dx=0.0, cap_s=1.0, vine=3, key_w=0.3, relief=True),
}


def rec_arch(rng: np.random.Generator, kit: Kit, *, style: Optional[str] = None,
             cap_main: Optional[dict] = None, strata_pat: Optional[Sequence[int]] = None,
             ramp_legs: tuple[str, str] = ("base", "alt"), barnacles: bool = False,
             patches: bool = False, feet: bool = True, vines: int = 0, crack: bool = True,
             grass: bool = True, leaves: bool = False, dust: bool = False, pool: bool = False,
             extra_ops: Sequence[dict] = (), keystone_kind: Any = None, leg_kind: Any = None,
             narrow: Optional[bool] = None) -> tuple[list[dict], list[dict]]:
    """Weathered natural stone arch: inward-leaning legs, a curved ring of leaning
    voussoir blocks, an off-centre crown slab and a real open vault beneath.

    ``style`` picks a per-biome silhouette (meadow / autumn / taiga / alpine / marsh /
    savanna / desert / rainforest / coastal / landmark).
    """
    style = style or kit.arch_style
    cfg = dict(ARCH_STYLES.get(style, ARCH_STYLES["classic"]))
    if narrow:
        cfg.update(gw=cfg["gw"] + 0.02, lw=(cfg["lw"][0] - 0.03, cfg["lw"][1] - 0.03),
                   lh=(cfg["lh"][0] - 0.04, cfg["lh"][1] - 0.04), ring=cfg["ring"] - 0.02,
                   crown_w=cfg["crown_w"] - 0.06, crown_h=cfg["crown_h"] - 0.02)
    pieces: list[dict] = []
    ops: list[dict] = []
    pat = tuple(strata_pat or kit.strata_pat)
    inv = tuple(-x for x in pat)
    gw = cfg["gw"]
    lw, rw = cfg["lw"]
    lh, rh = cfg["lh"]
    ring = cfg["ring"]
    sgn = 1 if rng.random() < 0.5 else -1
    do_strata = (style == "desert") or bool(strata_pat)
    # --- legs: lean inward slightly, different widths/heights, stepped bases ---
    leg_l = P(lw, lh, leg_kind or str(rng.choice(["prism5", "prism6", "prism4"])),
              dx=-(gw + lw / 2.0), dy=0.0, aspect=(1.0, 0.86, 1.12), top_scale=0.86,
              top_shift=(0.14, 0.0), yaw=float(rng.uniform(0.12, 0.34)), jitter=0.09,
              ramp=ramp_legs[0], lean=0.045, sep=False)
    if do_strata:
        leg_l["strata"] = strata(0.2, pat, fy0=0.24)
    pieces.append(leg_l)
    leg_r = P(rw, rh, str(rng.choice(["prism5", "prism6", "prism4"])),
              dx=(gw + rw / 2.0), dy=0.0, aspect=(1.0, 0.86, 1.12), top_scale=0.88,
              top_shift=(-0.14, 0.0), yaw=float(rng.uniform(0.9, 1.3)), jitter=0.09,
              ramp=ramp_legs[1], lean=-0.045, sep=True)
    if do_strata:
        leg_r["strata"] = strata(0.2, inv, fy0=0.24)
    pieces.append(leg_r)
    # stepped feet boulders at the outer edges (never inside the opening)
    if feet:
        fw = 0.24
        pieces.append(P(fw, 0.38, str(rng.choice(tuple(kit.comp_shapes))),
                        dx=-(gw + lw * 0.62), dy=0.0, ramp="base", sep=True,
                        yaw=float(rng.uniform(-0.45, 0.45)) * sgn, jitter=0.12))
        pieces.append(P(fw * 0.86, 0.32, str(rng.choice(tuple(kit.comp_shapes))),
                        dx=(gw + rw * 0.62), dy=0.0, ramp="alt", sep=True,
                        yaw=float(rng.uniform(-0.45, 0.45)) * sgn, jitter=0.12))
    # --- curved ring of voussoirs (each a chunky faceted block leaning with the curve) ---
    sb = min(lh, rh) - 0.06          # springline (bottom of the spring blocks)
    key_dx = 0.012 * sgn
    ring_defs = [
        ("L1", -(gw + ring * 0.42), -sb, ring, 0.22, +0.80, "alt", 0.0),
        ("R1", +(gw + ring * 0.42), -sb, ring, 0.22, -0.80, "base", 0.0),
        ("L2", -(gw - 0.005), -sb - 0.13, ring, 0.20, +0.44, "base", 0.0),
        ("R2", +(gw - 0.005), -sb - 0.13, ring, 0.20, -0.44, "alt", 0.0),
        ("KEY", key_dx, -sb - 0.22, cfg["key_w"], 0.20, 0.0, "base", 0.0),
    ]
    ring_kinds = ["cube", "cube", "prism4", "prism4", "hull"]
    for i, (nm, dx, dy, w, h, lean, rp, _) in enumerate(ring_defs):
        if nm == "KEY" and style == "landmark":
            w = cfg["key_w"]
            h = 0.24
            dy = -sb - 0.24
        pc = P(w, h, ring_kinds[i] if rng.random() < 0.65 else "prism4", dx=dx, dy=dy,
               aspect=(1.0, 0.86, 0.9), top_scale=float(rng.uniform(0.78, 0.9)) if ring_kinds[i] != "hull" else None,
               yaw=float(rng.uniform(-0.45, 0.45)), jitter=0.115, ramp=rp, sep=True, lean=lean)
        if nm == "KEY":
            pc["jitter"] = 0.085
            pc["top_scale"] = 0.84
        pieces.append(pc)
    # --- crown slab, off-centre, chunky and irregular (never a flat plank) ---
    crown_dy = -sb - 0.32
    crown = P(cfg["crown_w"], cfg["crown_h"], str(rng.choice(["cube", "hull", "dodeca"])),
              dx=cfg["crown_dx"] + 0.02 * sgn, dy=crown_dy, aspect=(1.2, 0.86, 0.7),
              top_scale=float(rng.uniform(0.76, 0.88)), yaw=float(rng.uniform(-0.4, 0.4)),
              jitter=0.11, ramp="base", sep=True)
    if cap_main and cfg["cap_s"] > 0:
        crown["cap"] = {**cap_main, "core": cap_main.get("core", 0.16) * cfg["cap_s"]}
    pieces.append(crown)
    top_ref = crown_dy - cfg["crown_h"] + 0.02
    # --- dressing ---
    if crack:
        ops.append(crack_op(kit, -(gw + lw * 0.5) - 0.03, -0.32, 0.22, branch=True))
        ops.append(crack_op(kit, (gw + rw * 0.5) - 0.02, -0.28, 0.18, branch=False))
        ops.append(crack_op(kit, cfg["crown_dx"] - 0.08, top_ref + 0.2, 0.16, branch=False))
    if patches and kit.patch:
        ops.append(patch_op(kit, cfg["crown_dx"] + 0.06, top_ref + 0.06, 0.15, 0.06, deep=False))
        ops.append(patch_op(kit, -(gw + lw * 0.55), -sb + 0.03, 0.09, 0.045, deep=False))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, cfg["crown_dx"], top_ref + 0.10, 0.28, 0.10, count=6))
    if dust:
        ops.append(dust_op(kit, cfg["crown_dx"], top_ref + 0.10, 0.28, 0.08, count=6))
    if barnacles or cfg.get("barnacles"):
        ops.append(barn_op(kit, -(gw + lw * 0.5), -0.16, 0.15, 0.10, count=6))
        ops.append(barn_op(kit, (gw + rw * 0.5) - 0.02, -0.14, 0.13, 0.09, count=5))
        ops.append(barn_op(kit, cfg["crown_dx"] + 0.04, top_ref + 0.16, 0.24, 0.06, count=4, tones=(1, 2)))
    if cfg.get("relief"):
        # carved rune/chisel relief marks on the keystone block
        ky = -sb - 0.22
        ops.append({"op": "crack", "dx": key_dx - 0.05, "dy": ky - 0.02, "length": 0.10, "branch": False})
        ops.append({"op": "crack", "dx": key_dx + 0.04, "dy": ky - 0.04, "length": 0.12, "branch": True})
        ops.append(patch_op(kit, key_dx + 0.03, top_ref + 0.12, 0.10, 0.05, deep=False))
    for i in range(max(vines, cfg.get("vine", 0))):
        vx = -(gw + 0.03) + 0.17 * i * sgn + float(rng.uniform(-0.03, 0.03))
        ops.append(vine_op(kit, vx, -sb - 0.10, 0.36 if style != "marsh" else 0.44, leaves=True))
    if pool:
        ops.append({"op": "pool", "dx": 0.0, "dy": -0.015, "rx": 0.13, "ry": 0.045,
                    "cap": "water", "wet": "dark"})
    if grass:
        ops += base_grass(kit, -(gw + lw * 0.62), (gw + rw * 0.62), blades=4, h=0.10, spread=2)
    return pieces, ops + list(extra_ops)


def rec_tor(rng: np.random.Generator, kit: Kit, *, variant: Optional[str] = None, giant: bool = True,
            cap_main: Optional[dict] = None, patch: bool = True, leaves: bool = False, dust: bool = False,
            cracks: int = 2, grass: bool = True, extra_ops: Sequence[dict] = (), vines: int = 0,
            rounded: Optional[bool] = None, comp_cap: Optional[dict] = None) -> tuple[list[dict], list[dict]]:
    """Giant pile formations.  Variants: classic, perched, double_crown, lean, kopje,
    stepped, karst_tor, cube_tor -- each a genuinely different silhouette."""
    variant = variant or kit.tor_style
    pieces: list[dict] = []
    ops: list[dict] = []
    c_kinds = tuple(kit.comp_shapes)
    sgn = 1 if rng.random() < 0.5 else -1
    u = lambda a, b: float(rng.uniform(a, b))
    top_marks: list[tuple[float, float, float, float]] = []
    top_dx, top_y = 0.0, -0.9
    crack_x, crack_y = 0.0, -0.4

    def round_kind(prefer_dodeca: bool = True) -> str:
        if rounded is False:
            return "cube"
        if rounded is True or prefer_dodeca:
            return str(rng.choice(["dodeca", "hull"]))
        return str(rng.choice(c_kinds))

    if variant == "classic":
        pieces.append(P(0.56, 0.56, round_kind(), dx=-0.22 * sgn, dy=0.0, aspect=(1.0, 0.86, 0.86),
                        yaw=u(0.1, 0.5) * sgn, jitter=0.12, ramp="alt", sep=None,
                        top_scale=0.84 if rounded is False else None))
        pieces.append(P(0.54, 0.62, str(rng.choice(["prism5", "hull", "dodeca"])), dx=0.24 * sgn, dy=0.0,
                        aspect=(1.0, 0.86, 0.95), yaw=u(0.9, 1.4), jitter=0.11, ramp="base", sep=True))
        top = P(0.58, 0.64, round_kind(), dx=u(-0.08, 0.04) * sgn, dy=-0.25, aspect=(1.0, 0.86, 0.92),
                yaw=u(-0.35, 0.35), jitter=0.12, ramp="base", sep=True)
        if cap_main:
            top["cap"] = cap_main
        pieces.append(top)
        pieces.append(P(0.38, 0.42, "cube" if rounded is False else "hull", dx=-0.30 * sgn, dy=0.0,
                        ramp="dark", sep=True, yaw=u(-0.4, 0.4), jitter=0.12))
        pieces.append(P(0.34, 0.34, "hull", dx=0.12 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.24, 0.26, "hull", dx=0.40 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = top["dx"], -0.94
        top_marks = [(top["dx"] - 0.04 * sgn, -0.86, 0.15, 0.07), (0.22 * sgn, -0.56, 0.1, 0.05)]
        crack_x, crack_y = top["dx"] - 0.04, -0.56
    elif variant == "perched":
        pieces.append(P(0.86, 0.30, "cube", dx=0.0, dy=0.0, aspect=(1.34, 0.84, 0.52), top_scale=0.86,
                        yaw=u(0.12, 0.34) * sgn, jitter=0.08, ramp="alt", sep=False))
        pieces.append(P(0.56, 0.36, str(rng.choice(["slab", "prism5"])), dx=-0.05 * sgn, dy=-0.14,
                        aspect=(1.15, 0.84, 0.8), top_scale=0.82, yaw=u(-0.3, 0.3), jitter=0.09,
                        ramp="base", sep=True))
        boulder = P(0.60, 0.42, round_kind(), dx=0.05 * sgn, dy=-0.32, aspect=(1.05, 0.86, 0.86),
                    yaw=u(-0.35, 0.35), jitter=0.12, ramp="base", sep=True)
        if cap_main:
            boulder["cap"] = cap_main
        pieces.append(boulder)
        bal = P(0.28, 0.20, str(rng.choice(["hull", "prism4"])), dx=0.14 * sgn, dy=-0.66,
                aspect=(1.1, 0.84, 0.8), top_scale=0.78, yaw=u(-0.4, 0.4), jitter=0.11, ramp="alt", sep=True)
        if comp_cap:
            bal["cap"] = comp_cap
        pieces.append(bal)
        pieces.append(P(0.28, 0.32, str(rng.choice(c_kinds)), dx=-0.34 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.28, 0.32, str(rng.choice(c_kinds)), dx=0.34 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = 0.05 * sgn, -0.84
        top_marks = [(0.05 * sgn, -0.76, 0.12, 0.06), (-0.05 * sgn, -0.40, 0.09, 0.045)]
        crack_x, crack_y = 0.02 * sgn, -0.54
    elif variant == "double_crown":
        pieces.append(P(0.50, 0.50, str(rng.choice(c_kinds)), dx=-0.24 * sgn, dy=0.0,
                        aspect=(1.0, 0.86, 0.86), yaw=u(0.1, 0.5) * sgn, jitter=0.12, ramp="alt", sep=None))
        pieces.append(P(0.46, 0.58, str(rng.choice(c_kinds)), dx=0.02 * sgn, dy=0.0,
                        aspect=(1.0, 0.86, 0.92), yaw=u(-0.3, 0.3), jitter=0.11, ramp="base", sep=True))
        pieces.append(P(0.50, 0.54, str(rng.choice(c_kinds)), dx=0.25 * sgn, dy=0.0,
                        aspect=(1.0, 0.86, 0.9), yaw=u(0.9, 1.4), jitter=0.11, ramp="alt", sep=True))
        cl = P(0.46, 0.46, round_kind(), dx=-0.17 * sgn, dy=-0.42, aspect=(1.0, 0.86, 0.9),
               yaw=u(-0.35, 0.35), jitter=0.12, ramp="base", sep=True)
        if cap_main:
            cl["cap"] = cap_main
        pieces.append(cl)
        cr = P(0.42, 0.40, round_kind(), dx=0.15 * sgn, dy=-0.38, aspect=(1.0, 0.86, 0.86),
               yaw=u(-0.35, 0.35), jitter=0.12, ramp="base", sep=True)
        if cap_main:
            cr["cap"] = comp_cap or {**cap_main, "core": cap_main.get("core", 0.16) * 0.8}
        pieces.append(cr)
        pieces.append(P(0.40, 0.32, "hull", dx=0.02 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = -0.17 * sgn, -0.95
        top_marks = [(-0.17 * sgn, -0.88, 0.14, 0.06), (0.15 * sgn, -0.76, 0.12, 0.055)]
        crack_x, crack_y = -0.19 * sgn, -0.56
    elif variant == "lean":
        pieces.append(P(0.90, 0.30, "cube", dx=0.0, dy=0.0, aspect=(1.34, 0.84, 0.5), top_scale=0.86,
                        yaw=u(0.12, 0.34) * sgn, jitter=0.08, ramp="alt", sep=False))
        boulder = P(0.62, 0.74, round_kind(), dx=-0.05 * sgn, dy=-0.14, aspect=(1.05, 0.86, 0.95),
                    yaw=u(-0.3, 0.3), jitter=0.13, ramp="base", sep=True, lean=0.2 * sgn)
        if cap_main:
            boulder["cap"] = cap_main
        pieces.append(boulder)
        pieces.append(P(0.32, 0.30, str(rng.choice(c_kinds)), dx=0.34 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.32, 0.26, str(rng.choice(c_kinds)), dx=-0.34 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = -0.10 * sgn, -0.9
        top_marks = [(-0.12 * sgn, -0.80, 0.13, 0.06), (0.32 * sgn, -0.22, 0.08, 0.04)]
        crack_x, crack_y = -0.08 * sgn, -0.56
    elif variant == "kopje":
        pieces.append(P(0.56, 0.56, round_kind(), dx=-0.23 * sgn, dy=0.0, aspect=(1.0, 0.86, 0.88),
                        yaw=u(0.1, 0.5) * sgn, jitter=0.12, ramp="alt", sep=None))
        pieces.append(P(0.54, 0.64, "hull" if rounded is not False else "cube", dx=0.22 * sgn, dy=0.0,
                        aspect=(1.0, 0.86, 0.95), yaw=u(0.9, 1.4), jitter=0.12, ramp="base", sep=True))
        b3 = P(0.60, 0.58, round_kind(), dx=0.02 * sgn, dy=-0.28, aspect=(1.0, 0.86, 0.9),
               yaw=u(-0.35, 0.35), jitter=0.12, ramp="base", sep=True)
        if cap_main:
            b3["cap"] = cap_main
        pieces.append(b3)
        pieces.append(P(0.32, 0.36, str(rng.choice(c_kinds)), dx=-0.32 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.28, 0.32, str(rng.choice(c_kinds)), dx=0.36 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.36, 0.26, "hull", dx=0.06 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = 0.02 * sgn, -0.94
        top_marks = [(0.02 * sgn, -0.86, 0.15, 0.065), (0.20 * sgn, -0.56, 0.1, 0.05)]
        crack_x, crack_y = 0.0, -0.56
    elif variant == "stepped":
        pat = kit.strata_pat
        s1 = P(0.94, 0.34, "slab", dx=0.0, dy=0.0, aspect=(1.36, 0.84, 0.5), top_scale=0.86,
               yaw=u(0.14, 0.36) * sgn, jitter=0.08, ramp="alt", sep=False,
               strata=strata(0.2, tuple(pat), fy0=0.5))
        pieces.append(s1)
        s2 = P(0.72, 0.34, "slab", dx=-0.08 * sgn, dy=-0.22, aspect=(1.3, 0.84, 0.5), top_scale=0.84,
               yaw=u(-0.34, -0.12) * sgn, jitter=0.08, ramp="base", sep=True,
               strata=strata(0.22, tuple(-x for x in pat), fy0=0.5))
        pieces.append(s2)
        s3 = P(0.50, 0.30, "slab", dx=0.08 * sgn, dy=-0.40, aspect=(1.26, 0.84, 0.52), top_scale=0.82,
               yaw=u(-0.3, 0.3) * sgn, jitter=0.08, ramp="alt", sep=True,
               strata=strata(0.24, tuple(pat), fy0=0.55))
        pieces.append(s3)
        capstone = P(0.44, 0.34, round_kind(), dx=-0.02 * sgn, dy=-0.56, aspect=(1.1, 0.86, 0.86),
                     yaw=u(-0.35, 0.35), jitter=0.12, ramp="base", sep=True)
        if cap_main:
            capstone["cap"] = cap_main
        pieces.append(capstone)
        pieces.append(P(0.24, 0.30, str(rng.choice(c_kinds)), dx=0.38 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.22, 0.28, str(rng.choice(c_kinds)), dx=-0.38 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = -0.02 * sgn, -1.0
        top_marks = [(-0.02 * sgn, -0.92, 0.13, 0.055), (0.08 * sgn, -0.72, 0.11, 0.05)]
        crack_x, crack_y = -0.10 * sgn, -0.64
    elif variant == "karst_tor":
        pieces.append(P(0.86, 0.30, "hull", dx=0.0, dy=0.0, aspect=(1.2, 0.86, 0.7),
                        yaw=u(-0.3, 0.3), jitter=0.11, ramp="dark", sep=None))
        mid = P(0.66, 0.48, str(rng.choice(["dodeca", "prism6", "hull"])), dx=-0.06 * sgn, dy=-0.14,
                aspect=(1.0, 0.86, 1.0), yaw=u(0.1, 0.5) * sgn, jitter=0.12, ramp="base", sep=True, rng_side=0.06)
        if cap_main:
            mid["cap"] = {**cap_main, "core": cap_main.get("core", 0.16) * 0.55}
        pieces.append(mid)
        upper = P(0.56, 0.44, str(rng.choice(["prism5", "dodeca", "prism6"])), dx=0.08 * sgn, dy=-0.37,
                  aspect=(1.0, 0.86, 1.0), yaw=u(-0.6, -0.1), jitter=0.11, ramp="alt", sep=True,
                  rng_side=0.06, lean=u(-0.07, 0.07))
        if cap_main:
            upper["cap"] = cap_main
        pieces.append(upper)
        pieces.append(P(0.34, 0.32, str(rng.choice(c_kinds)), dx=-0.33 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.30, 0.36, str(rng.choice(c_kinds)), dx=0.35 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = 0.08 * sgn, -0.9
        top_marks = [(0.08 * sgn, -0.82, 0.13, 0.055), (-0.12 * sgn, -0.54, 0.11, 0.05)]
        crack_x, crack_y = -0.04 * sgn, -0.54
    elif variant == "cube_tor":
        pieces.append(P(0.56, 0.50, "cube", dx=-0.23 * sgn, dy=0.0, aspect=(1.1, 0.84, 0.85), top_scale=0.84,
                        yaw=u(0.1, 0.5) * sgn, jitter=0.1, ramp="alt", sep=None))
        pieces.append(P(0.52, 0.58, "cube", dx=0.22 * sgn, dy=0.0, aspect=(1.08, 0.84, 0.95), top_scale=0.8,
                        yaw=u(0.8, 1.3), jitter=0.1, ramp="base", sep=True))
        b3 = P(0.62, 0.46, str(rng.choice(["prism5", "slab"])), dx=0.0, dy=-0.25, aspect=(1.1, 0.84, 0.8),
               top_scale=0.78, yaw=u(-0.3, 0.3), jitter=0.1, ramp="base", sep=True)
        if cap_main:
            b3["cap"] = cap_main
        pieces.append(b3)
        crown = P(0.36, 0.26, "prism4" if rng.random() < 0.5 else "cube", dx=0.10 * sgn, dy=-0.58,
                  aspect=(1.0, 0.84, 0.76), top_scale=0.78, yaw=u(-0.4, 0.4), jitter=0.1, ramp="alt", sep=True)
        if comp_cap:
            crown["cap"] = comp_cap
        pieces.append(crown)
        pieces.append(P(0.40, 0.34, str(rng.choice(c_kinds)), dx=-0.30 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.30, 0.30, str(rng.choice(c_kinds)), dx=0.14 * sgn, dy=0.0, ramp="dark", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = 0.10 * sgn, -0.97
        top_marks = [(0.10 * sgn, -0.88, 0.11, 0.05), (-0.08 * sgn, -0.72, 0.12, 0.055)]
        crack_x, crack_y = -0.04 * sgn, -0.58
    else:
        raise ValueError(f"unknown tor variant {variant!r}")

    for i in range(int(cracks)):
        ops.append(crack_op(kit, crack_x + (0.16 * i - 0.08) * sgn, crack_y + 0.12 * i,
                            0.2 + 0.04 * i, branch=(i == 0), wide=True))
    if patch and kit.patch:
        for (px_, py_, prx, pry) in top_marks[:2]:
            ops.append(patch_op(kit, px_, py_, prx, pry, deep=False))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, top_dx, top_y + 0.10, 0.30, 0.11, count=7))
        ops.append(litter_op(kit, 0.06 * sgn, -0.02, 0.36, 0.03, count=4))
    if dust:
        ops.append(dust_op(kit, top_dx, top_y + 0.09, 0.30, 0.10, count=7))
    for i in range(vines):
        vx = (-0.30 + 0.16 * i) * sgn + float(rng.uniform(-0.03, 0.03))
        ops.append(vine_op(kit, vx, top_y + 0.16, 0.36, leaves=True))
    if grass:
        ops += base_grass(kit, -0.47, 0.45, blades=4, h=0.11, spread=3)
    return pieces, ops + list(extra_ops)


def rec_hero(rng: np.random.Generator, kit: Kit, *, variant: Optional[str] = None,
             cap_main: Optional[dict] = None, patch: bool = True, leaves: bool = False,
             dust: bool = False, cracks: int = 2, grass: bool = True, extra_ops: Sequence[dict] = (),
             comp_cap: Optional[dict] = None, vines: int = 0,
             strata_spec: Optional[dict] = None) -> tuple[list[dict], list[dict]]:
    """Giant hero boulder variants: dome, slab, escarpment, twin_peak, bluff, boss, butte."""
    variant = variant or kit.hero_style
    pieces: list[dict] = []
    ops: list[dict] = []
    c_kinds = tuple(kit.comp_shapes)
    sgn = 1 if rng.random() < 0.5 else -1
    u = lambda a, b: float(rng.uniform(a, b))
    top_marks: list[tuple[float, float, float, float]] = []
    top_dx, top_y = 0.0, -0.94
    crack_x, crack_y = 0.0, -0.58
    pat = kit.strata_pat

    if variant == "dome":
        pieces.append(P(0.26, 0.46, str(rng.choice(c_kinds)), dx=-0.37 * sgn, dy=-0.01, ramp="dark", sep=None,
                        yaw=u(-0.5, 0.5), jitter=0.13))
        main = P(0.74, 0.96, str(rng.choice(["dodeca", "hull", "icosa"])), dx=-0.05 * sgn, dy=0.0,
                 aspect=(1.08, 0.86, 0.84), yaw=u(-0.4, 0.4), jitter=0.13, ramp="base", sep=True)
        if cap_main:
            main["cap"] = cap_main
        pieces.append(main)
        pieces.append(P(0.30, 0.40, str(rng.choice(c_kinds)), dx=0.35 * sgn, dy=-0.02, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12,
                        **({"cap": comp_cap} if comp_cap else {})))
        pieces.append(P(0.24, 0.30, str(rng.choice(c_kinds)), dx=0.04 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = -0.05 * sgn, -0.95
        top_marks = [(-0.05 * sgn, -0.86, 0.17, 0.08), (0.34 * sgn, -0.34, 0.1, 0.05)]
        crack_x, crack_y = -0.10 * sgn, -0.58
    elif variant == "slab":
        pieces.append(P(0.28, 0.52, str(rng.choice(c_kinds)), dx=-0.38 * sgn, dy=0.0, ramp="dark", sep=None,
                        yaw=u(-0.5, 0.5), jitter=0.13))
        main = P(0.66, 0.90, str(rng.choice(["cube", "prism5"])), dx=-0.04 * sgn, dy=0.0,
                 aspect=(0.88, 0.76, 1.36), top_scale=u(0.78, 0.86), yaw=u(0.08, 0.28) * sgn,
                 jitter=0.085, ramp="base", sep=True)
        if cap_main:
            main["cap"] = cap_main
        if strata_spec:
            main["strata"] = strata_spec
        pieces.append(main)
        step = P(0.38, 0.22, "prism4" if rng.random() < 0.5 else "cube", dx=0.02 * sgn, dy=-0.68,
                 aspect=(1.1, 0.84, 0.8), top_scale=0.8, yaw=u(-0.4, 0.4), jitter=0.1, ramp="alt", sep=True)
        if cap_main:
            step["cap"] = {**cap_main, "core": cap_main.get("core", 0.16) * 0.75}
        pieces.append(step)
        pieces.append(P(0.30, 0.42, str(rng.choice(c_kinds)), dx=0.34 * sgn, dy=-0.02, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12,
                        **({"cap": comp_cap} if comp_cap else {})))
        top_dx, top_y = 0.02 * sgn, -0.88
        top_marks = [(0.02 * sgn, -0.80, 0.12, 0.06), (-0.06 * sgn, -0.72, 0.11, 0.05)]
        crack_x, crack_y = -0.08 * sgn, -0.58
    elif variant == "escarpment":
        b0 = P(0.94, 0.42, "cube", dx=0.0, dy=0.0, aspect=(1.35, 0.84, 0.5), top_scale=0.86,
               yaw=u(0.14, 0.34) * sgn, jitter=0.08, ramp="alt", sep=False,
               strata=strata(0.2, tuple(pat), fy0=0.52))
        pieces.append(b0)
        mid = P(0.68, 0.36, "cube", dx=-0.08 * sgn, dy=-0.32, aspect=(1.3, 0.84, 0.5), top_scale=0.84,
                yaw=u(-0.34, -0.12) * sgn, jitter=0.08, ramp="base", sep=True,
                strata=strata(0.22, tuple(-x for x in pat), fy0=0.5))
        pieces.append(mid)
        up = P(0.46, 0.30, "cube" if rng.random() < 0.5 else "prism4", dx=0.10 * sgn, dy=-0.62,
               aspect=(1.26, 0.84, 0.54), top_scale=0.82, yaw=u(-0.3, 0.3) * sgn, jitter=0.08,
               ramp="base", sep=True)
        if cap_main:
            up["cap"] = cap_main
        pieces.append(up)
        pieces.append(P(0.30, 0.36, str(rng.choice(c_kinds)), dx=0.38 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.30, 0.34, str(rng.choice(c_kinds)), dx=-0.36 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = 0.10 * sgn, -0.92
        top_marks = [(0.10 * sgn, -0.84, 0.13, 0.055), (-0.08 * sgn, -0.58, 0.12, 0.05)]
        crack_x, crack_y = -0.08 * sgn, -0.52
    elif variant == "twin_peak":
        pieces.append(P(0.92, 0.38, "cube" if rng.random() < 0.5 else "hull", dx=0.0, dy=0.0,
                        aspect=(1.3, 0.86, 0.62), top_scale=0.84, yaw=u(0.12, 0.34) * sgn,
                        jitter=0.09, ramp="alt", sep=False))
        lp = P(0.42, 0.74, "prism5" if rng.random() < 0.6 else "prism4", dx=-0.20 * sgn, dy=-0.16,
               aspect=(1.0, 0.86, 1.5), top_scale=u(0.4, 0.5), yaw=u(0.2, 0.5) * sgn, jitter=0.09,
               ramp="base", sep=True, lean=u(-0.05, 0.05), top_shift=(0.08 * sgn, 0.0))
        if cap_main:
            lp["cap"] = cap_main
        pieces.append(lp)
        rp = P(0.36, 0.56, "prism5", dx=0.18 * sgn, dy=-0.16, aspect=(1.0, 0.86, 1.4),
               top_scale=u(0.44, 0.56), yaw=u(0.7, 1.1), jitter=0.09, ramp="alt", sep=True,
               lean=u(-0.06, 0.06))
        if cap_main:
            rp["cap"] = comp_cap or {**cap_main, "core": cap_main.get("core", 0.16) * 0.8}
        pieces.append(rp)
        pieces.append(P(0.28, 0.34, str(rng.choice(c_kinds)), dx=0.36 * sgn, dy=-0.01, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.24, 0.28, str(rng.choice(c_kinds)), dx=-0.39 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = -0.20 * sgn, -0.96
        top_marks = [(-0.20 * sgn, -0.86, 0.1, 0.055), (0.18 * sgn, -0.72, 0.09, 0.05)]
        crack_x, crack_y = -0.22 * sgn, -0.56
    elif variant == "bluff":
        # A steep, broad rock face: massive base, narrower flat shoulder nested on
        # top (never a wider slab perched like a hat) and low flanking boulders.
        base = P(0.90, 0.64, str(rng.choice(["dodeca", "hull", "hull"])), dx=-0.02 * sgn, dy=0.0,
                 aspect=(1.12, 0.86, 0.92), yaw=u(-0.3, 0.3), jitter=0.12, ramp="alt", sep=False,
                 top_scale=0.8 if rng.random() < 0.4 else None)
        pieces.append(base)
        top = P(0.60, 0.48, str(rng.choice(["hull", "prism5", "dodeca"])), dx=0.08 * sgn, dy=-0.44,
                aspect=(1.0, 0.86, 0.86), yaw=u(-0.35, 0.35), jitter=0.12, ramp="base", sep=True,
                lean=u(-0.05, 0.05))
        if cap_main:
            top["cap"] = cap_main
        pieces.append(top)
        pieces.append(P(0.32, 0.38, str(rng.choice(c_kinds)), dx=-0.36 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        pieces.append(P(0.26, 0.30, str(rng.choice(c_kinds)), dx=0.38 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = 0.08 * sgn, -0.92
        top_marks = [(0.08 * sgn, -0.84, 0.14, 0.065), (-0.28 * sgn, -0.4, 0.09, 0.045)]
        crack_x, crack_y = -0.04 * sgn, -0.58
    elif variant == "boss":
        pieces.append(P(0.28, 0.42, str(rng.choice(c_kinds)), dx=-0.36 * sgn, dy=0.0, ramp="dark", sep=None,
                        yaw=u(-0.5, 0.5), jitter=0.13))
        main = P(0.72, 0.96, str(rng.choice(["dodeca", "hull", "dodeca"])), dx=-0.05 * sgn, dy=0.0,
                 aspect=(1.06, 0.86, 0.92), yaw=u(-0.38, 0.38), jitter=0.13, ramp="base", sep=True)
        if cap_main:
            main["cap"] = cap_main
        pieces.append(main)
        pieces.append(P(0.36, 0.46, str(rng.choice(c_kinds)), dx=0.32 * sgn, dy=0.0, ramp="alt", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12,
                        **({"cap": comp_cap} if comp_cap else {})))
        pieces.append(P(0.26, 0.30, str(rng.choice(c_kinds)), dx=0.04 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = -0.05 * sgn, -0.95
        top_marks = [(-0.05 * sgn, -0.86, 0.16, 0.08), (0.32 * sgn, -0.4, 0.09, 0.05)]
        crack_x, crack_y = -0.12 * sgn, -0.58
    elif variant == "butte":
        pieces.append(P(0.30, 0.52, str(rng.choice(c_kinds)), dx=-0.39 * sgn, dy=0.0, ramp="dark", sep=None,
                        yaw=u(-0.5, 0.5), jitter=0.13))
        main = P(0.56, 0.98, "cube" if rng.random() < 0.6 else "prism5", dx=-0.07 * sgn, dy=0.0,
                 aspect=(0.9, 0.78, 1.45), top_scale=u(0.7, 0.78), yaw=u(0.1, 0.3) * sgn, jitter=0.085,
                 ramp="base", sep=True)
        if strata_spec:
            main["strata"] = strata_spec
        if cap_main:
            main["cap"] = cap_main
        pieces.append(main)
        front = P(0.52, 0.50, str(rng.choice(["cube", "prism5"])), dx=0.25 * sgn, dy=0.0,
                  aspect=(1.22, 0.84, 0.62), top_scale=0.84, yaw=u(-0.34, -0.12) * sgn, jitter=0.085,
                  ramp="alt", sep=True)
        if strata_spec:
            front["strata"] = strata_spec
        pieces.append(front)
        pieces.append(P(0.30, 0.30, str(rng.choice(c_kinds)), dx=0.08 * sgn, dy=0.0, ramp="base", sep=True,
                        yaw=u(-0.5, 0.5), jitter=0.12))
        top_dx, top_y = -0.07 * sgn, -0.98
        top_marks = [(-0.07 * sgn, -0.9, 0.13, 0.06), (0.25 * sgn, -0.5, 0.1, 0.05)]
        crack_x, crack_y = -0.12 * sgn, -0.6
    else:
        raise ValueError(f"unknown hero variant {variant!r}")

    for i in range(int(cracks)):
        ops.append(crack_op(kit, crack_x + (0.16 * i - 0.08) * sgn, crack_y + 0.1 * i,
                            0.22 + 0.04 * i, branch=(i == 0), wide=True))
    if patch and kit.patch:
        for (px_, py_, prx, pry) in top_marks[:2]:
            ops.append(patch_op(kit, px_, py_, prx, pry, deep=False))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, top_dx, top_y + 0.1, 0.30, 0.11, count=7))
        ops.append(litter_op(kit, 0.06 * sgn, -0.02, 0.36, 0.03, count=4))
    if dust:
        ops.append(dust_op(kit, top_dx, top_y + 0.09, 0.30, 0.10, count=7))
    for i in range(vines):
        vx = (-0.3 + 0.17 * i) * sgn + float(rng.uniform(-0.03, 0.03))
        ops.append(vine_op(kit, vx, top_y + 0.16, 0.36, leaves=True))
    if grass:
        ops += base_grass(kit, -0.45, 0.45, blades=4, h=0.10, spread=3)
    return pieces, ops + list(extra_ops)


# ---------------------------------------------------------------------------
# R2 smooth / eroded boulder recipes (rounded superellipsoid boulders, flat value bands)
# ---------------------------------------------------------------------------
def smooth_op(w: float, h: float, *, dx: float = 0.0, dy: float = 0.0, style: str = "boulder",
              ramp: str = "base", sep: Any = None, lumps: int = 1, grooves: int = 0, bands: int = 0,
              pits: int = 0, crack: float = 0.0, chips: int = 0, cap: Optional[dict] = None,
              contact: Optional[int] = None, lumpiness: Optional[float] = None) -> dict[str, Any]:
    d: dict[str, Any] = {"op": "smooth", "dx": dx, "dy": dy, "w": w, "h": h, "style": style,
                         "ramp": ramp, "lumps": int(lumps), "grooves": int(grooves), "bands": int(bands),
                         "pits": int(pits), "crack": float(crack), "chips": int(chips)}
    if sep is not None:
        d["sep"] = sep
    if cap:
        d["cap"] = cap
    if contact is not None:
        d["contact"] = contact
    if lumpiness is not None:
        d["lumpiness"] = float(lumpiness)
    return d


def smooth_cap(kit: Kit, core: float = 0.15, drips: int = 2, name: Optional[str] = None, **kw: Any) -> dict[str, Any]:
    """Cap dict for smooth_op: ``core`` is a fraction of the smooth rock's own height."""
    d: dict[str, Any] = {"name": name or kit.cap, "core": core, "drips": drips}
    d.update(kw)
    return d


def rec_smooth_pebbles(rng: np.random.Generator, kit: Kit, *, cap_main: Optional[dict] = None,
                       extra_ops: Sequence[dict] = ()) -> tuple[list[dict], list[dict]]:
    """Water-worn river pebbles (2-4 smooth stones sharing one outer outline)."""
    sgn = 1 if rng.random() < 0.5 else -1
    ops: list[dict] = []
    # small backing pebble
    ops.append(smooth_op(0.34, 0.56, dx=-0.30 * sgn, dy=-0.04, style="pebble", ramp="alt", lumps=1))
    main = smooth_op(0.60, 0.92, dx=-0.06 * sgn, dy=0.0, style="pebble", ramp="base", lumps=1)
    if cap_main:
        main["cap"] = cap_main
    ops.append(main)
    ops.append(smooth_op(0.44, 0.64, dx=0.27 * sgn, dy=0.0, style="pebble", ramp="alt", lumps=1, sep="deep"))
    if rng.random() < 0.7:
        ops.append(smooth_op(0.30, 0.42, dx=0.06 * sgn, dy=0.0, style="pebble", ramp="base", lumps=0, sep="deep"))
    if rng.random() < 0.75:
        ops += base_grass(kit, -0.34, 0.34, blades=3, h=0.18, spread=1)
    return [], ops + list(extra_ops)


def rec_smooth_small(rng: np.random.Generator, kit: Kit, *, style: Optional[str] = None,
                     cap_main: Optional[dict] = None, crack: bool = False, pits: int = 1,
                     patch: bool = False, extra_ops: Sequence[dict] = ()) -> tuple[list[dict], list[dict]]:
    sgn = 1 if rng.random() < 0.5 else -1
    style = style or str(rng.choice(["boulder", "dome", "egg"]))
    ops: list[dict] = [
        smooth_op(0.74, 0.95, dx=0.06 * sgn, dy=0.0, style=style, ramp="base", lumps=1,
                  grooves=1, bands=0, pits=pits, crack=0.22 if crack else 0.0, chips=1,
                  **({"cap": cap_main} if cap_main else {})),
        smooth_op(0.36, 0.50, dx=-0.33 * sgn, dy=0.0, style="pebble", ramp="alt", lumps=1, sep="outline",
                  chips=0, lumpiness=0.16),
    ]
    if patch and kit.patch:
        ops.append(patch_op(kit, 0.02 * sgn, -0.86, 0.13, 0.06, deep=False))
    ops += base_grass(kit, -0.36 if sgn>0 else -0.40, 0.40 if sgn>0 else 0.36, blades=4, h=0.15, spread=2)
    return [], ops + list(extra_ops)


def rec_smooth_boulder(rng: np.random.Generator, kit: Kit, *, variant: str = "smooth",
                       style: Optional[str] = None, cap_main: Optional[dict] = None,
                       comp_cap: Optional[dict] = None, patch: bool = False, leaves: bool = False,
                       dust: bool = False, extra_ops: Sequence[dict] = (), grass: bool = True) -> tuple[list[dict], list[dict]]:
    """Eroded smooth boulder.  ``variant='smooth'``: one rounded boulder + pebble;
    ``variant='eroded'``: twin weathered boulders with grooves / pits."""
    sgn = 1 if rng.random() < 0.5 else -1
    ops: list[dict] = []
    if variant == "smooth":
        style = style or str(rng.choice(["boulder", "dome", "egg"]))
        main = smooth_op(0.78, 0.95, dx=-0.08 * sgn, dy=0.0, style=style, ramp="base", lumps=2,
                         grooves=1, bands=1, pits=1, crack=0.28, chips=1)
        if cap_main:
            main["cap"] = cap_main
        ops.append(main)
        peb = smooth_op(0.34, 0.48, dx=0.32 * sgn, dy=0.0, style="pebble", ramp="alt", lumps=1, sep="outline",
                        lumpiness=0.15)
        if comp_cap:
            peb["cap"] = comp_cap
        ops.append(peb)
        main_top, main_dx = -0.92, -0.08 * sgn
    else:
        style = style or str(rng.choice(["boulder", "egg", "slab"]))
        main = smooth_op(0.72, 0.95, dx=-0.10 * sgn, dy=0.0, style=style, ramp="base", lumps=2,
                         grooves=1, bands=1, pits=2, crack=0.3, chips=2)
        if cap_main:
            main["cap"] = {**cap_main, "core": cap_main.get("core", 0.15) * 0.8}
        ops.append(main)
        twin = smooth_op(0.44, 0.68, dx=0.27 * sgn, dy=0.0, style=str(rng.choice(["boulder", "egg"])),
                         ramp="alt", lumps=1, grooves=1, bands=0, pits=1, sep="outline", chips=1)
        if comp_cap:
            twin["cap"] = comp_cap
        ops.append(twin)
        main_top, main_dx = -0.82, -0.28 * sgn
    if patch and kit.patch:
        ops.append(patch_op(kit, main_dx, main_top + 0.08, 0.15, 0.075, deep=False))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, main_dx, main_top + 0.08, 0.28, 0.11, count=6))
        ops.append(litter_op(kit, 0.02 * sgn, -0.02, 0.36, 0.03, count=3))
    if dust:
        ops.append(dust_op(kit, main_dx, main_top + 0.08, 0.26, 0.10, count=6))
    if grass:
        ops += base_grass(kit, -0.42, 0.40, blades=4, h=0.15, spread=2)
    return [], ops + list(extra_ops)


def rec_smooth_whaleback(rng: np.random.Generator, kit: Kit, *, cap_main: Optional[dict] = None,
                         comp_cap: Optional[dict] = None, patch: bool = False, leaves: bool = False,
                         dust: bool = False, vines: int = 0, kelp: bool = False, barnacles: bool = False,
                         extra_ops: Sequence[dict] = (), grass: bool = True) -> tuple[list[dict], list[dict]]:
    """Giant smooth whaleback dome (eroded granite boss) with a flanking dome + pebble."""
    sgn = 1 if rng.random() < 0.5 else -1
    ops: list[dict] = []
    main = smooth_op(0.84, 0.95, dx=-0.04 * sgn, dy=0.0, style="whale", ramp="base", lumps=2,
                     grooves=1, bands=2, pits=1, crack=0.2, chips=1, lumpiness=0.10)
    if cap_main:
        main["cap"] = cap_main
    ops.append(main)
    flank = smooth_op(0.30, 0.60, dx=0.34 * sgn, dy=0.0, style="dome", ramp="alt", lumps=1,
                      grooves=1, bands=1, pits=0, sep="outline", chips=1, lumpiness=0.14)
    if comp_cap:
        flank["cap"] = comp_cap
    ops.append(flank)
    ops.append(smooth_op(0.24, 0.32, dx=-0.37 * sgn, dy=0.0, style="pebble", ramp="alt", lumps=1, sep="outline",
                         lumpiness=0.16))
    if patch and kit.patch:
        ops.append(patch_op(kit, -0.06 * sgn, -0.80, 0.18, 0.075, deep=False))
        ops.append(patch_op(kit, 0.34 * sgn, -0.58, 0.09, 0.05, deep=False))
    if leaves and kit.leaves:
        ops.append(leaves_op(kit, -0.04 * sgn, -0.80, 0.34, 0.12, count=8))
        ops.append(litter_op(kit, 0.06 * sgn, -0.02, 0.40, 0.03, count=4))
    if dust:
        ops.append(dust_op(kit, -0.04 * sgn, -0.80, 0.34, 0.10, count=8))
    for i in range(vines):
        vx = (-0.30 + 0.18 * i) * sgn + float(rng.uniform(-0.03, 0.03))
        ops.append(vine_op(kit, vx, -0.80, 0.42, leaves=True))
    if barnacles:
        ops.append(barn_op(kit, -0.10 * sgn, -0.18, 0.34, 0.12, count=10))
        ops.append(barn_op(kit, 0.30 * sgn, -0.2, 0.18, 0.1, count=5))
    if kelp:
        ops.append(kelp_op(kit, -0.34 * sgn, -0.62, 0.36))
        ops.append(kelp_op(kit, 0.30 * sgn, -0.5, 0.28))
    if grass:
        ops += base_grass(kit, -0.46, 0.44, blades=4, h=0.11, spread=3)
    return [], ops + list(extra_ops)


def inst_op(o: dict[str, Any], aw: float, ah: float) -> dict[str, Any]:
    k = o["op"]
    q = dict(o)
    q["dx"] = o.get("dx", 0.0) * aw
    q["dy"] = o.get("dy", 0.0) * ah
    if k == "grass":
        q["h"] = max(2, int(round(o.get("h", 0.14) * ah)))
    elif k in ("patch", "leaves", "litter", "dust", "barnacles"):
        q["rx"] = o.get("rx", 0.15) * aw
        q["ry"] = o.get("ry", 0.07) * ah
    elif k == "crack":
        q["length"] = max(3, int(round(o.get("length", 0.28) * ah)))
    elif k in ("vine", "kelp"):
        q["length"] = max(4, int(round(o.get("length", 0.4) * ah)))
    elif k == "crystal":
        q["w"] = max(4, int(round(o.get("w", 0.2) * aw)))
        q["h"] = max(6, int(round(o.get("h", 0.6) * ah)))
    elif k == "smooth":
        q["w"] = max(5, int(round(o.get("w", 0.5) * aw)))
        q["h"] = max(5, int(round(o.get("h", 0.6) * ah)))
        cd = o.get("cap")
        if cd:
            c = dict(cd)
            c["core"] = max(1, int(round(c.get("core", 0.16) * q["h"])))
            q["cap"] = c
    elif k == "vein":
        q["pts"] = [(px * aw, py * ah) for px, py in o["pts"]]
    elif k == "lava":
        q["paths"] = [[(px * aw, py * ah) for px, py in path] for path in o["paths"]]
    elif k in ("geode", "pool", "crater"):
        q["rx"] = o.get("rx", 0.25) * aw
        q["ry"] = o.get("ry", 0.13) * ah
    elif k == "runes":
        pass
    elif k == "driftwood":
        q["pts"] = [(px * aw, py * ah) for px, py in o["pts"]]
        q["thickness"] = max(2.0, o.get("thickness", 0.09) * ah)
    elif k == "glint":
        if "box" in o:
            fx, fy, fw, fh = o["box"]
            q["box"] = (fx * aw, fy * ah, fw * aw, fh * ah)
    elif k in ("flower", "crumb"):
        pass
    else:
        raise ValueError(f"unknown normalized op {k!r}")
    return q


def instantiate(entry: dict[str, Any]) -> dict[str, Any]:
    w, h, bo = entry["target_w"], entry["target_h"], entry["bo"]
    # 1px outline on each side + ``bo`` shadow rows are added by finalize()
    aw = max(6, w - 4)
    ah = max(6, h - bo - 2)
    rec = entry["recipe"]
    pieces: list[dict[str, Any]] = []
    for pc in rec["pieces"]:
        q = dict(pc)
        q["w"] = max(4, int(round(pc["w"] * aw)))
        q["h"] = max(4, int(round(pc["h"] * ah)))
        q["dx"] = int(round(pc.get("dx", 0.0) * aw))
        q["dy"] = int(round(pc.get("dy", 0.0) * ah))
        if "cap" in q and q["cap"] is not None:
            c = dict(q["cap"])
            c["core"] = max(1, int(round(c.get("core", 0.16) * q["h"])))
            if "y_limit" in c:
                c.pop("y_limit")
            q["cap"] = c
        if "strata" in q and q["strata"] is not None:
            s = dict(q["strata"])
            s["band_h"] = max(2, int(round(s.get("band_h", 0.14) * q["h"])))
            q["strata"] = s
        if "carve" in q and q["carve"] is not None:
            c = dict(q["carve"])
            c["top_w"] = max(1.2, c.get("top_w", 0.14) * q["w"])
            c["bottom_w"] = max(0.8, c.get("bottom_w", 0.02) * q["w"])
            q["carve"] = c
        if "ops" in q:
            q["ops"] = [inst_op(o, aw, ah) for o in q["ops"]]
        pieces.append(q)
    ops = [inst_op(o, aw, ah) for o in rec.get("ops", [])]
    return {"pieces": pieces, "ops": ops}
