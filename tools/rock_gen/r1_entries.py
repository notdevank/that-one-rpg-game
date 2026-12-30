"""R2 entry catalog -- 266 rock / boulder / giant formation sprites (216 faceted + 50 smooth).

180 biome rocks (9 biomes x 20) + 18 Coastal + 18 Special (ores, crystals,
landmarks).  Every entry has its own ID, target size, archetype and recipe.
"""

from __future__ import annotations

from typing import Any, Callable, Sequence

import numpy as np

from r1_roster import (
    E, KITS, P, barn_op, base_grass, cap, crack_op, dust_op, foot_patch_op, glint_op, grass_op,
    instantiate, kelp_op, leaves_op, litter_op, moss_cap, patch_op, rec_arch,
    rec_boulder, rec_hero, rec_ledges, rec_menhir, rec_pebbles, rec_small, rec_spire,
    rec_split, rec_tor, snow_cap, stable_seed, strata, vine_op,
    rec_smooth_pebbles, rec_smooth_small, rec_smooth_boulder, rec_smooth_whaleback,
)


def add(out: list, eid: str, biome: str, sc: str, arch: str, tags: Sequence[str],
        w: int, h: int, bo: int, fn: Callable[[np.random.Generator, Any], tuple]) -> None:
    kit = KITS[biome]
    rng = np.random.default_rng(stable_seed(eid) & 0x7FFFFFFF)
    pieces, ops = fn(rng, kit)
    out.append(E(eid, biome, sc, arch, tags, w, h, bo, pieces, ops))


# ===========================================================================
# custom Special recipes
# ===========================================================================
ORE_GLINT = {
    "iron": (252, 214, 164), "copper": (255, 234, 190), "gold": (255, 248, 200),
    "silver": (255, 255, 255), "coal": (168, 182, 204), "amber_quartz": (255, 244, 194),
}


def rec_ore(rng: np.random.Generator, kit, ore: str, *, host: str = "host", host_kind: str = "dodeca",
            host_w: float = 0.86, host_h: float = 0.94, vein_pts: Sequence = (),
            chunks: int = 2, cap_main: dict | None = None, patina: bool = False,
            dust: bool = False, extra_ops: Sequence = (), crack: bool = True,
            vein_width: int = 2, host_aspect: tuple | None = None, host_top_scale: float | None = None,
            host_yaw: float | None = None, host_dy: float = 0.0, host_dx: float = 0.0,
            host_carve: dict | None = None, host_strata: dict | None = None,
            second_host: dict | None = None, extra_veins: Sequence[dict] = (),
            chunk_kind: str = "hull") -> tuple[list, list]:
    """Ore outcrop: faceted host (shape per ore) + chunky ore seam + nuggets + loose chunks."""
    ore_key = "ore_" + ore
    pieces: list[dict] = []
    if second_host is not None:
        sh = dict(second_host)
        pieces.append(P(sh.get("w", 0.94), sh.get("h", 0.5), sh.get("kind", "cube"), dx=sh.get("dx", 0.0),
                        dy=sh.get("dy", 0.0), aspect=sh.get("aspect", (1.35, 0.84, 0.52)),
                        top_scale=sh.get("top_scale", 0.85), yaw=float(rng.uniform(-0.3, 0.3)),
                        jitter=sh.get("jitter", 0.08), ramp=sh.get("ramp", "alt"), sep=False,
                        strata=sh.get("strata")))
    main = P(host_w, host_h, host_kind, dx=host_dx, dy=host_dy,
             aspect=host_aspect or (1.0, 0.84, 0.84), top_scale=host_top_scale,
             yaw=host_yaw if host_yaw is not None else float(rng.uniform(-0.35, 0.35)),
             jitter=0.115, ramp=host, sep=bool(second_host) or chunks >= 2)
    if cap_main:
        main["cap"] = cap_main
    if host_carve:
        main["carve"] = host_carve
    if host_strata:
        main["strata"] = host_strata
    if chunks >= 2:
        pieces.append(P(0.24, 0.34, chunk_kind, dx=-0.37, dy=0.0, ramp=ore_key, sep=None,
                        yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.12,
                        glint={"color": ORE_GLINT[ore], "count": 1}))
    pieces.append(main)
    if chunks >= 1:
        pieces.append(P(0.26, 0.30, chunk_kind, dx=0.37, dy=0.0, ramp=ore_key, sep=True,
                        yaw=float(rng.uniform(-0.45, 0.45)), jitter=0.12,
                        glint={"color": ORE_GLINT[ore], "count": 1}))
    if chunks >= 3:
        pieces.append(P(0.20, 0.22, "prism4", dx=0.02, dy=0.0, ramp=ore_key, sep=True,
                        yaw=float(rng.uniform(-0.45, 0.45)), jitter=0.11,
                        glint={"color": ORE_GLINT[ore], "count": 1}))
    ops: list[dict] = [{"op": "vein", "dx": 0.0, "dy": 0.0, "host": host, "ore": ore,
                        "pts": list(vein_pts), "width": vein_width, "glints": 4}]
    if patina:
        ops[0]["patina"] = "patina"
        ops[0]["patina_px"] = 5
    for ev in extra_veins:
        v = dict(ev)
        v.setdefault("host", host)
        v.setdefault("ore", ore)
        v.setdefault("width", 2)
        v.setdefault("glints", 2)
        v.setdefault("dx", 0.0)
        v.setdefault("dy", 0.0)
        if patina and "patina" not in v:
            v["patina"] = "patina"
            v["patina_px"] = 3
        ops.append({"op": "vein", **v})
    if crack:
        ops.append(crack_op(kit, -0.26, -0.24, 0.2, branch=True))
    if dust:
        ops.append(dust_op(kit, 0.0, -0.6, 0.22, 0.1, count=4))
    ops += base_grass(kit, -0.44, 0.44, blades=3, h=0.08, spread=2)
    return pieces, ops + list(extra_ops)


def rec_crystal(rng: np.random.Generator, kit, cname: str, *, host: str = "host_dark",
                host_kind: str = "dodeca", host_w: float = 0.86, host_h: float = 0.36,
                crystals: Sequence[dict] = (), front: Sequence[dict] = (),
                after: Sequence[dict] = (), patch: bool = False, dust: bool = False,
                grass: bool = True) -> tuple[list, list]:
    pieces: list[dict] = []
    host_ops = [
        {"op": "crystal", "dx": c["dx"], "dy": c["dy"], "w": c["w"], "h": c["h"], "ramp": cname,
         "kind": c.get("kind", "crystal6"), "lean": c.get("lean", 0.0), "glint": True,
         "glints": c.get("glints", 2)}
        for c in crystals
    ]
    host_pc = P(host_w, host_h, host_kind, dx=0.0, dy=0.0, aspect=(1.0, 0.84, 0.72),
                yaw=float(rng.uniform(-0.35, 0.35)), jitter=0.12, ramp=host, sep=False,
                ops=host_ops)
    pieces.append(host_pc)
    for f in front:
        pc = P(f["w"], f["h"], f.get("kind", "hull"), dx=f["dx"], dy=f.get("dy", 0.0),
               ramp=f.get("ramp", host), sep=True, aspect=f.get("aspect", (1.0, 0.84, 0.84)),
               yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.11)
        if f.get("glint"):
            pc["glint"] = f["glint"]
        pieces.append(pc)
    ops: list[dict] = list(after)
    if patch and kit.patch:
        ops.append(foot_patch_op(kit, -0.3, rx=0.11, ry=0.055))
    if dust:
        ops.append(dust_op(kit, 0.0, -0.3, 0.24, 0.08, count=5))
    if grass:
        ops += base_grass(kit, -0.42, 0.4, blades=3, h=0.08, spread=2)
    return pieces, ops


def rec_geode(rng: np.random.Generator, kit, *, host: str = "host", host_kind: str = "cube",
              host_w: float = 0.9, host_h: float = 0.92, top_scale: float | None = 0.8,
              mouth: Sequence[dict] = (), front: Sequence[dict] = (),
              after: Sequence[dict] = (), dust: bool = False) -> tuple[list, list]:
    pieces: list[dict] = []
    main = P(host_w, host_h, host_kind, dx=0.0, aspect=(1.0, 0.84, 0.84), top_scale=top_scale,
             yaw=float(rng.uniform(-0.3, 0.3)), jitter=0.10, ramp=host, sep=False)
    pieces.append(main)
    for f in front:
        pieces.append(P(f["w"], f["h"], f.get("kind", "hull"), dx=f["dx"], dy=f.get("dy", 0.0),
                        ramp=f.get("ramp", host), sep=True, aspect=(1.0, 0.84, 0.84),
                        yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.11))
    ops: list[dict] = []
    for m in mouth:
        ops.append({"op": "geode", "dx": m["dx"], "dy": m["dy"], "rx": m["rx"], "ry": m["ry"],
                    "ramp": m.get("ramp", "geode_quartz"), "host": host})
    ops += after
    if dust:
        ops.append(dust_op(kit, 0.0, -0.66, 0.24, 0.12, count=6))
    ops += base_grass(kit, -0.42, 0.42, blades=3, h=0.08, spread=2)
    return pieces, ops


def rec_basalt(rng: np.random.Generator, kit, columns: Sequence[dict], *,
               after: Sequence[dict] = ()) -> tuple[list, list]:
    pieces: list[dict] = []
    for i, c in enumerate(columns):
        pc = P(c["w"], c["h"], c.get("kind", "prism6"), dx=c["dx"], dy=c.get("dy", 0.0),
               aspect=c.get("aspect", (1.0, 0.9, 2.2)), jitter=c.get("jitter", 0.035),
               top_scale=c.get("top_scale", 0.96), yaw=c.get("yaw"), ramp=c.get("ramp", "basalt"),
               sep=c.get("sep", i > 0), flat=True, lean=c.get("lean", 0.0))
        if c.get("cap"):
            pc["cap"] = c["cap"]
        pieces.append(pc)
    ops: list[dict] = list(after)
    return pieces, ops


def rec_lava(rng: np.random.Generator, kit, *, host_w: float = 0.72, host_h: float = 0.94,
             front: Sequence[dict] = (), paths: Sequence = (), ember: bool = True,
             extra_ops: Sequence = ()) -> tuple[list, list]:
    pieces: list[dict] = [
        P(host_w, host_h, "dodeca", dx=-0.06, aspect=(1.0, 0.84, 0.86),
          yaw=float(rng.uniform(-0.35, 0.35)), jitter=0.12, ramp="lava", sep=bool(front)),
    ]
    for f in front:
        pieces.append(P(f["w"], f["h"], f.get("kind", "hull"), dx=f["dx"], dy=f.get("dy", 0.0),
                        ramp="lava", sep=True, yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.12))
    ops: list[dict] = [{"op": "lava", "dx": 0.0, "dy": 0.0, "paths": list(paths), "width": 2,
                        "hot_frac": 0.55}]
    if ember:
        ops.append({"op": "crack", "dx": -0.3, "dy": -0.26, "length": 0.18, "branch": False})
    ops += list(extra_ops)
    return pieces, ops


def rec_runestone(rng: np.random.Generator, kit, *, glyphs=("algiz", "kenaz", "tiwaz"),
                  glow: str = "host", cap_main: dict | None = None) -> tuple[list, list]:
    pieces: list[dict] = [
        P(0.42, 0.34, "hull", dx=-0.28, dy=0.0, ramp="alt", sep=None,
          yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.12),
    ]
    shaft = P(0.72, 0.92, "cube", dx=0.03, dy=0.0, aspect=(0.84, 0.72, 1.5), top_scale=0.86,
              yaw=0.16, jitter=0.07, ramp="base", sep=True)
    if cap_main:
        shaft["cap"] = cap_main
    pieces.append(shaft)
    pieces.append(P(0.32, 0.32, "hull", dx=0.36, dy=0.0, ramp="alt", sep=True,
                    yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.12))
    ops: list[dict] = [
        {"op": "runes", "dx": 0.03, "dy": -0.50, "glyphs": list(glyphs), "height": 5,
         "spacing": 6, "step": 2, "glow": glow, "host": "base"},
        foot_patch_op(kit, -0.26, rx=0.10, ry=0.05),
        patch_op(kit, 0.04, -0.86, 0.11, 0.05, deep=False),
        crack_op(kit, 0.24, -0.3, 0.14, branch=False),
    ]
    ops += base_grass(kit, -0.36, 0.4, blades=4, h=0.09, spread=2)
    return pieces, ops


def rec_cairn(rng: np.random.Generator, kit, *, cap_main: dict | None = None) -> tuple[list, list]:
    stones = [
        (0.00, 0.0, 0.92, 0.24, "cube", "alt", 0.86),
        (0.04, -0.18, 0.80, 0.22, "cube", "base", 0.84),
        (-0.04, -0.34, 0.66, 0.22, "dodeca", "alt", None),
        (0.03, -0.50, 0.50, 0.20, "cube", "base", 0.84),
        (-0.02, -0.64, 0.38, 0.20, "dodeca", "alt", None),
        (0.02, -0.80, 0.22, 0.18, "hull", "base", None),
    ]
    pieces: list[dict] = []
    for i, (dx, dy, w, h, kind, rp, ts) in enumerate(stones):
        pc = P(w, h, kind, dx=dx + float(rng.uniform(-0.015, 0.015)), dy=dy,
               aspect=(1.22, 0.84, 0.62) if kind == "cube" else (1.05, 0.84, 0.72),
               top_scale=ts, yaw=float(rng.uniform(-0.35, 0.35)), jitter=0.09, ramp=rp,
               sep=(i > 0))
        if i == 4 and cap_main:
            pc["cap"] = {**cap_main, "core": cap_main["core"] * 0.6, "drips": 1}
        pieces.append(pc)
    ops: list[dict] = [
        foot_patch_op(kit, -0.26, rx=0.09, ry=0.05),
        patch_op(kit, 0.14, -0.62, 0.08, 0.045, deep=False),
        crack_op(kit, 0.12, -0.2, 0.12, branch=False),
    ]
    ops += base_grass(kit, -0.4, 0.4, blades=4, h=0.09, spread=2)
    return pieces, ops


def rec_crater(rng: np.random.Generator, kit) -> tuple[list, list]:
    pieces: list[dict] = []
    # back rim (drawn first, behind the bowl)
    for dx, w, h, rp in ((-0.31, 0.30, 0.56, "meteorite"), (0.03, 0.34, 0.76, "host_dark"),
                         (0.35, 0.28, 0.52, "meteorite")):
        pieces.append(P(w, h, "hull" if rp == "meteorite" else "cube",
                        dx=dx + float(rng.uniform(-0.02, 0.02)), dy=0.0,
                        aspect=(1.05, 0.84, 0.82), top_scale=0.8, ramp=rp,
                        yaw=float(rng.uniform(-0.35, 0.35)), jitter=0.11, sep=dx > -0.2))
    # wide scorched floor; the crater bowl op paints over it before the front rim
    floor = P(0.82, 0.46, "cube", dx=0.0, dy=0.0, aspect=(1.45, 0.84, 0.46), top_scale=0.88,
              yaw=0.24, jitter=0.06, ramp="host_dark", sep=True,
              ops=[{"op": "crater", "dx": 0.0, "dy": -0.22, "rx": 0.31, "ry": 0.16,
                    "ramp": "meteorite", "shard": "meteorite"}])
    pieces.append(floor)
    # low front rim chunks (keep the bowl visible)
    for dx, w, h, rp in ((-0.34, 0.26, 0.26, "meteorite"), (-0.07, 0.22, 0.20, "host"),
                         (0.25, 0.26, 0.24, "meteorite"), (0.43, 0.18, 0.22, "host_dark")):
        pieces.append(P(w, h, "hull", dx=dx + float(rng.uniform(-0.015, 0.015)), dy=0.0, ramp=rp,
                        sep=True, yaw=float(rng.uniform(-0.4, 0.4)), jitter=0.12,
                        glint={"color": (196, 190, 216), "count": 1} if rp == "meteorite" else None))
    # meteorite shard wedged at the front rim
    pieces.append(P(0.16, 0.18, "prism5", dx=0.05, dy=0.0, aspect=(0.9, 0.8, 0.95), jitter=0.1,
                    ramp="meteorite", sep=True, yaw=0.3,
                    glint={"color": (232, 226, 248), "count": 2}))
    ops: list[dict] = [
        crack_op(kit, -0.27, -0.26, 0.14, branch=False),
        crack_op(kit, 0.34, -0.2, 0.12, branch=False),
        dust_op(kit, 0.0, -0.3, 0.34, 0.12, count=6, cap_name="sand"),
    ]
    ops += base_grass(kit, -0.46, 0.46, blades=3, h=0.07, spread=2)
    return pieces, ops


# ===========================================================================
# 9 biomes x 20
# ===========================================================================
def biome_meadow(out: list) -> None:
    B = "EmeraldMeadow"
    add(out, "rock_meadow_pebble_01", B, "pebble", "twin stream cobbles", ["pebble", "pair"], 26, 21, 2,
        lambda r, k: rec_pebbles(r, k, "pair"))
    add(out, "rock_meadow_pebble_02", B, "pebble", "three meadow shards", ["pebble", "triple"], 28, 22, 2,
        lambda r, k: rec_pebbles(r, k, "triple"))
    add(out, "rock_meadow_pebble_cluster_gravel", B, "pebble", "cobble gravel heap", ["pebble", "heap"], 30, 23, 2,
        lambda r, k: rec_pebbles(r, k, "heap"))
    add(out, "rock_meadow_pebble_mossy", B, "pebble", "moss-capped twin cobbles", ["pebble", "moss"], 25, 23, 2,
        lambda r, k: rec_pebbles(r, k, "big_small", cap_main=moss_cap(k, 0.18, 1)))
    add(out, "rock_meadow_small_01", B, "small", "angular fieldstone", ["small", "angular"], 32, 28, 3,
        lambda r, k: rec_small(r, k))
    add(out, "rock_meadow_small_mossy", B, "small", "moss-backed fieldstone", ["small", "moss"], 34, 30, 3,
        lambda r, k: rec_small(r, k, cap_main=moss_cap(k, 0.18, 2), patch=True))
    add(out, "rock_meadow_small_cracked", B, "small", "weathered cracked stone", ["small", "cracked"], 36, 29, 3,
        lambda r, k: rec_small(r, k, crack=True, top_scale=0.84, patch=True))
    add(out, "rock_meadow_small_stepping", B, "small", "flat stepping slab", ["small", "slab"], 40, 24, 3,
        lambda r, k: rec_small(r, k, stepping=True, patch=True))
    add(out, "rock_meadow_boulder_01", B, "boulder", "chunky shouldered boulder", ["boulder", "faceted"], 46, 42, 4,
        lambda r, k: rec_boulder(r, k))
    add(out, "rock_meadow_boulder_mossy", B, "boulder", "moss-crowned boulder", ["boulder", "moss"], 50, 44, 4,
        lambda r, k: rec_boulder(r, k, cap_main=moss_cap(k, 0.17, 2), patch=True,
                                 comp_cap=moss_cap(k, 0.18, 1)))
    add(out, "rock_meadow_boulder_split", B, "boulder", "clefted meadow boulder", ["boulder", "split"], 54, 44, 4,
        lambda r, k: rec_split(r, k, patch=True))
    add(out, "rock_meadow_boulder_twin", B, "boulder", "twin flank boulders", ["boulder", "twin"], 58, 46, 4,
        lambda r, k: rec_boulder(r, k, comp=2, patch=True, cap_main=moss_cap(k, 0.14, 1)))
    add(out, "rock_meadow_outcrop_ledges", B, "outcrop", "mossy three-tier ledge", ["outcrop", "ledges"], 74, 50, 4,
        lambda r, k: rec_ledges(r, k, tiers=3, cap_main=moss_cap(k, 0.16, 2), patch=True))
    add(out, "rock_meadow_outcrop_shelf", B, "outcrop", "flat limestone shelf", ["outcrop", "shelf"], 78, 46, 4,
        lambda r, k: rec_ledges(r, k, shelf=True, patch=True))
    add(out, "rock_meadow_outcrop_moss_bed", B, "outcrop", "low mossy rock bed", ["outcrop", "moss"], 72, 46, 4,
        lambda r, k: rec_ledges(r, k, moss_bed=True, cap_main=moss_cap(k, 0.16, 2), patch=True))
    add(out, "rock_meadow_spire_menhir", B, "spire", "mossy standing menhir", ["spire", "menhir"], 46, 80, 3,
        lambda r, k: rec_menhir(r, k, cap_main=moss_cap(k, 0.15, 2), patch=True))
    add(out, "rock_meadow_spire_notched", B, "spire", "twin pinnacle stack", ["spire", "notched"], 52, 92, 3,
        lambda r, k: rec_spire(r, k, "stacked", cap_main=moss_cap(k, 0.18, 2), patch=True))
    add(out, "rock_meadow_giant_hero", B, "giant", "giant meadow boulder", ["giant", "hero"], 106, 94, 5,
        lambda r, k: rec_hero(r, k, variant="dome", patch=True,
                                 cap_main=moss_cap(k, 0.12, 2), comp_cap=moss_cap(k, 0.2, 1)))
    add(out, "rock_meadow_giant_tor", B, "giant", "moss-capped tor", ["giant", "tor"], 116, 102, 5,
        lambda r, k: rec_tor(r, k, variant="classic", cap_main=moss_cap(k, 0.14, 2), patch=True, cracks=2))
    add(out, "rock_meadow_giant_arch", B, "giant", "mossy meadow stone arch", ["giant", "arch"], 122, 98, 5,
        lambda r, k: rec_arch(r, k, style="meadow", cap_main=moss_cap(k, 0.16, 2), patches=True, vines=2))


def biome_autumn(out: list) -> None:
    B = "AutumnWoodland"
    add(out, "rock_autumn_pebble_01", B, "pebble", "twin russet cobbles", ["pebble", "pair"], 26, 21, 2,
        lambda r, k: rec_pebbles(r, k, "pair"))
    add(out, "rock_autumn_pebble_02", B, "pebble", "leaf-strewn shards", ["pebble", "triple"], 28, 22, 2,
        lambda r, k: rec_pebbles(r, k, "triple",
                                 extra_ops=[leaves_op(k, -0.1, -0.1, 0.3, 0.16, count=3, only_top=False)]))
    add(out, "rock_autumn_pebble_cluster_gravel", B, "pebble", "russet gravel heap", ["pebble", "heap"], 30, 23, 2,
        lambda r, k: rec_pebbles(r, k, "heap",
                                 extra_ops=[leaves_op(k, 0.0, -0.08, 0.34, 0.18, count=3, only_top=False)]))
    add(out, "rock_autumn_pebble_leafy", B, "pebble", "leaf-capped twin cobbles", ["pebble", "leaves"], 26, 23, 2,
        lambda r, k: rec_pebbles(r, k, "big_small", cap_main=cap("leaf_orange", 0.2, 1)))
    add(out, "rock_autumn_small_01", B, "small", "angular woodland stone", ["small", "angular"], 33, 28, 3,
        lambda r, k: rec_small(r, k, top_scale=0.82))
    add(out, "rock_autumn_small_leafy", B, "small", "leaf-draped stone", ["small", "leaves"], 35, 30, 3,
        lambda r, k: rec_small(r, k, cap_main=cap("leaf_gold", 0.18, 2), leaves=True))
    add(out, "rock_autumn_small_cracked", B, "small", "cracked autumn rock", ["small", "cracked"], 36, 29, 3,
        lambda r, k: rec_small(r, k, crack=True, patch=True))
    add(out, "rock_autumn_small_stepping", B, "small", "leaf-littered stepping slab", ["small", "slab"], 40, 25, 3,
        lambda r, k: rec_small(r, k, stepping=True,
                               extra_ops=[leaves_op(k, 0.0, -0.5, 0.3, 0.2, count=4, only_top=False)]))
    add(out, "rock_autumn_boulder_01", B, "boulder", "shouldered woodland boulder", ["boulder", "faceted"], 47, 42, 4,
        lambda r, k: rec_boulder(r, k))
    add(out, "rock_autumn_boulder_leaf_pile", B, "boulder", "leaf-covered boulder", ["boulder", "leaves"], 51, 44, 4,
        lambda r, k: rec_boulder(r, k, leaves=True, patch=True, cap_main=cap("leaf_gold", 0.15, 2),
                                 comp_cap=cap("leaf_orange", 0.18, 1)))
    add(out, "rock_autumn_boulder_split", B, "boulder", "clefted autumn boulder", ["boulder", "split"], 54, 44, 4,
        lambda r, k: rec_split(r, k, leaves=True, patch=True))
    add(out, "rock_autumn_boulder_twin", B, "boulder", "twin autumn boulders", ["boulder", "twin"], 58, 46, 4,
        lambda r, k: rec_boulder(r, k, comp=2, leaves=True, patch=True))
    add(out, "rock_autumn_outcrop_ledges", B, "outcrop", "two-tier woodland ledge", ["outcrop", "ledges"], 74, 50, 4,
        lambda r, k: rec_ledges(r, k, tiers=2, leaves=True, patch=True))
    add(out, "rock_autumn_outcrop_shelf", B, "outcrop", "wide autumn shelf slab", ["outcrop", "shelf"], 78, 46, 4,
        lambda r, k: rec_ledges(r, k, shelf=True, leaves=True, patch=True))
    add(out, "rock_autumn_outcrop_leaf_bed", B, "outcrop", "leaf-littered rock bed", ["outcrop", "bed"], 72, 46, 4,
        lambda r, k: rec_ledges(r, k, moss_bed=True, leaves=True, patch=True))
    add(out, "rock_autumn_spire_menhir", B, "spire", "mossy autumn menhir", ["spire", "menhir"], 46, 80, 3,
        lambda r, k: rec_menhir(r, k, cap_main=moss_cap(k, 0.13, 2), leaves=True, patch=True))
    add(out, "rock_autumn_spire_leaning", B, "spire", "leaning autumn spire", ["spire", "leaning"], 52, 92, 3,
        lambda r, k: rec_spire(r, k, "stacked", cap_main=cap("leaf_crimson", 0.18, 2), leaves=True, patch=True))
    add(out, "rock_autumn_giant_hero", B, "giant", "giant autumn boulder", ["giant", "hero"], 106, 94, 5,
        lambda r, k: rec_hero(r, k, variant="slab", leaves=True, patch=True,
                                 cap_main=cap("leaf_gold", 0.11, 2), comp_cap=moss_cap(k, 0.15, 1)))
    add(out, "rock_autumn_giant_split", B, "giant", "giant split autumn boulder", ["giant", "split"], 114, 100, 5,
        lambda r, k: rec_split(r, k, giant=True, comps=2, leaves=True, patch=True,
                               cap_main=cap("leaf_gold", 0.12, 3)))
    add(out, "rock_autumn_giant_tor", B, "giant", "leaf-strewn autumn tor", ["giant", "tor"], 116, 102, 5,
        lambda r, k: rec_tor(r, k, variant="perched", cap_main=cap("leaf_orange", 0.14, 2), leaves=True, patch=True, cracks=2))


def biome_taiga(out: list) -> None:
    B = "BorealTaiga"
    add(out, "rock_taiga_pebble_01", B, "pebble", "twin taiga cobbles", ["pebble", "pair"], 26, 21, 2,
        lambda r, k: rec_pebbles(r, k, "pair"))
    add(out, "rock_taiga_pebble_02", B, "pebble", "three cool shards", ["pebble", "triple"], 28, 22, 2,
        lambda r, k: rec_pebbles(r, k, "triple"))
    add(out, "rock_taiga_pebble_cluster_gravel", B, "pebble", "glacial gravel heap", ["pebble", "heap"], 30, 23, 2,
        lambda r, k: rec_pebbles(r, k, "heap"))
    add(out, "rock_taiga_pebble_lichen", B, "pebble", "lichen-spotted cobbles", ["pebble", "lichen"], 26, 23, 2,
        lambda r, k: rec_pebbles(r, k, "big_small", cap_main=moss_cap(k, 0.18, 1)))
    add(out, "rock_taiga_small_01", B, "small", "angular taiga stone", ["small", "angular"], 32, 28, 3,
        lambda r, k: rec_small(r, k))
    add(out, "rock_taiga_small_mossy", B, "small", "mossy taiga stone", ["small", "moss"], 34, 30, 3,
        lambda r, k: rec_small(r, k, cap_main=moss_cap(k, 0.18, 2), patch=True))
    add(out, "rock_taiga_small_cracked", B, "small", "frost-split taiga rock", ["small", "cracked"], 36, 29, 3,
        lambda r, k: rec_small(r, k, crack=True, top_scale=0.82, patch=True))
    add(out, "rock_taiga_small_stepping", B, "small", "lichen stepping slab", ["small", "slab"], 40, 24, 3,
        lambda r, k: rec_small(r, k, stepping=True, patch=True))
    add(out, "rock_taiga_boulder_01", B, "boulder", "chunky taiga boulder", ["boulder", "faceted"], 46, 42, 4,
        lambda r, k: rec_boulder(r, k))
    add(out, "rock_taiga_boulder_mossy", B, "boulder", "moss-backed taiga boulder", ["boulder", "moss"], 50, 44, 4,
        lambda r, k: rec_boulder(r, k, cap_main=moss_cap(k, 0.17, 2), patch=True,
                                 comp_cap=moss_cap(k, 0.18, 1)))
    add(out, "rock_taiga_boulder_split", B, "boulder", "clefted taiga boulder", ["boulder", "split"], 54, 44, 4,
        lambda r, k: rec_split(r, k, patch=True))
    add(out, "rock_taiga_boulder_twin", B, "boulder", "twin taiga boulders", ["boulder", "twin"], 58, 46, 4,
        lambda r, k: rec_boulder(r, k, comp=2, patch=True, cap_main=moss_cap(k, 0.14, 1)))
    add(out, "rock_taiga_outcrop_ledges", B, "outcrop", "three-tier taiga ledge", ["outcrop", "ledges"], 74, 50, 4,
        lambda r, k: rec_ledges(r, k, tiers=3, cap_main=moss_cap(k, 0.16, 2), patch=True))
    add(out, "rock_taiga_outcrop_shelf", B, "outcrop", "cold granite shelf", ["outcrop", "shelf"], 78, 46, 4,
        lambda r, k: rec_ledges(r, k, shelf=True, patch=True))
    add(out, "rock_taiga_outcrop_bog_bed", B, "outcrop", "mossy taiga rock bed", ["outcrop", "bed"], 72, 46, 4,
        lambda r, k: rec_ledges(r, k, moss_bed=True, cap_main=moss_cap(k, 0.16, 2), patch=True))
    add(out, "rock_taiga_spire_menhir", B, "spire", "lichen menhir", ["spire", "menhir"], 46, 80, 3,
        lambda r, k: rec_menhir(r, k, cap_main=moss_cap(k, 0.15, 2), patch=True))
    add(out, "rock_taiga_spire_stacked", B, "spire", "stacked taiga tor spire", ["spire", "stacked"], 52, 93, 3,
        lambda r, k: rec_spire(r, k, "stacked", cap_main=moss_cap(k, 0.18, 2), patch=True))
    add(out, "rock_taiga_giant_hero", B, "giant", "giant taiga boulder", ["giant", "hero"], 106, 94, 5,
        lambda r, k: rec_hero(r, k, variant="escarpment", patch=True,
                                 cap_main=moss_cap(k, 0.12, 2), comp_cap=moss_cap(k, 0.2, 1)))
    add(out, "rock_taiga_giant_ridge", B, "giant", "long glacial ridge boulder", ["giant", "ridge"], 124, 88, 5,
        lambda r, k: rec_ledges(r, k, tiers=4, cap_main=moss_cap(k, 0.14, 3), patch=True, crack=True, comp=True))
    add(out, "rock_taiga_giant_tor", B, "giant", "mossy taiga tor", ["giant", "tor"], 116, 102, 5,
        lambda r, k: rec_tor(r, k, variant="double_crown", comp_cap=moss_cap(k, 0.15, 2), cap_main=moss_cap(k, 0.14, 2), patch=True, cracks=2))


def biome_alpine(out: list) -> None:
    B = "SnowyAlpine"
    add(out, "rock_alpine_pebble_01", B, "pebble", "twin alpine cobbles", ["pebble", "pair"], 26, 21, 2,
        lambda r, k: rec_pebbles(r, k, "pair"))
    add(out, "rock_alpine_pebble_02", B, "pebble", "three scree shards", ["pebble", "triple"], 28, 22, 2,
        lambda r, k: rec_pebbles(r, k, "triple"))
    add(out, "rock_alpine_pebble_cluster_gravel", B, "pebble", "snow-dusted scree heap", ["pebble", "heap"], 30, 23, 2,
        lambda r, k: rec_pebbles(r, k, "heap",
                                 extra_ops=[dust_op(k, 0.0, -0.16, 0.34, 0.12, count=4, cap_name="snow")]))
    add(out, "rock_alpine_pebble_snowdrift", B, "pebble", "snow-capped cobbles", ["pebble", "snow"], 26, 23, 2,
        lambda r, k: rec_pebbles(r, k, "big_small", cap_main=snow_cap(0.24, 1)))
    add(out, "rock_alpine_small_01", B, "small", "angular alpine stone", ["small", "angular"], 32, 28, 3,
        lambda r, k: rec_small(r, k))
    add(out, "rock_alpine_small_snowcap", B, "small", "snow-capped alpine stone", ["small", "snow"], 34, 31, 3,
        lambda r, k: rec_small(r, k, top_scale=0.82, cap_main=snow_cap(0.18, 2), patch=True))
    add(out, "rock_alpine_small_cracked", B, "small", "frost-cracked stone", ["small", "cracked"], 36, 29, 3,
        lambda r, k: rec_small(r, k, crack=True, patch=True))
    add(out, "rock_alpine_small_stepping", B, "small", "frosted stepping slab", ["small", "slab"], 40, 25, 3,
        lambda r, k: rec_small(r, k, stepping=True,
                               extra_ops=[dust_op(k, 0.0, -0.4, 0.3, 0.12, count=4, cap_name="snow")]))
    add(out, "rock_alpine_boulder_01", B, "boulder", "chunky alpine boulder", ["boulder", "faceted"], 46, 42, 4,
        lambda r, k: rec_boulder(r, k))
    add(out, "rock_alpine_boulder_snowcap", B, "boulder", "snow-crowned alpine boulder", ["boulder", "snow"], 50, 45, 4,
        lambda r, k: rec_boulder(r, k, cap_main=snow_cap(0.16, 3), patch=True,
                                 comp_cap=snow_cap(0.18, 2)))
    add(out, "rock_alpine_boulder_split", B, "boulder", "frost-split alpine boulder", ["boulder", "split"], 54, 44, 4,
        lambda r, k: rec_split(r, k, patch=True))
    add(out, "rock_alpine_boulder_twin", B, "boulder", "twin alpine boulders", ["boulder", "twin"], 58, 46, 4,
        lambda r, k: rec_boulder(r, k, comp=2, patch=True, cap_main=snow_cap(0.14, 2)))
    add(out, "rock_alpine_outcrop_ledges", B, "outcrop", "snowy three-tier ledge", ["outcrop", "ledges"], 74, 50, 4,
        lambda r, k: rec_ledges(r, k, tiers=3, cap_main=snow_cap(0.15, 3), patch=True))
    add(out, "rock_alpine_outcrop_snow_shelf", B, "outcrop", "snow-laden shelf slab", ["outcrop", "shelf"], 78, 47, 4,
        lambda r, k: rec_ledges(r, k, shelf=True, cap_main=snow_cap(0.17, 3), patch=True))
    add(out, "rock_alpine_outcrop_ridge", B, "outcrop", "frost-bitten rock ridge", ["outcrop", "ridge"], 74, 48, 4,
        lambda r, k: rec_ledges(r, k, moss_bed=True, cap_main=snow_cap(0.17, 3), patch=True))
    add(out, "rock_alpine_spire_crag", B, "spire", "snow-laden alpine crag", ["spire", "snow"], 56, 96, 3,
        lambda r, k: rec_spire(r, k, "crag", cap_main=snow_cap(0.17, 3), snow_ledges=True, patch=False, crack=True,
                               extra_ops=[dust_op(k, -0.16, -0.4, 0.14, 0.06, count=3, cap_name="snow")]))
    add(out, "rock_alpine_spire_notched", B, "spire", "notched ice spire", ["spire", "notched"], 52, 94, 3,
        lambda r, k: rec_spire(r, k, "stacked", cap_main=snow_cap(0.17, 3), patch=False, crack=True,
                               extra_ops=[dust_op(k, 0.0, -0.36, 0.2, 0.06, count=3, cap_name="snow")]))
    add(out, "rock_alpine_giant_hero", B, "giant", "giant snow-capped boulder", ["giant", "snow"], 106, 96, 5,
        lambda r, k: rec_hero(r, k, variant="twin_peak", patch=True,
                                 cap_main=snow_cap(0.10, 3), comp_cap=snow_cap(0.16, 2)))
    add(out, "rock_alpine_giant_split", B, "giant", "giant glacial split boulder", ["giant", "split"], 114, 100, 5,
        lambda r, k: rec_split(r, k, giant=True, comps=2, patch=True,
                               cap_main=snow_cap(0.12, 4)))
    add(out, "rock_alpine_giant_crag", B, "giant", "giant snow-laden crag", ["giant", "crag"], 112, 122, 5,
        lambda r, k: rec_spire(r, k, "crag", cap_main=snow_cap(0.16, 4), snow_ledges=True, crack=True,
                               extra_ops=[dust_op(k, -0.12, -0.5, 0.2, 0.08, count=5, cap_name="snow")]))


def biome_marsh(out: list) -> None:
    B = "GloamfenMarsh"
    add(out, "rock_marsh_pebble_01", B, "pebble", "twin bog cobbles", ["pebble", "pair"], 26, 21, 2,
        lambda r, k: rec_pebbles(r, k, "pair"))
    add(out, "rock_marsh_pebble_02", B, "pebble", "three marsh shards", ["pebble", "triple"], 28, 22, 2,
        lambda r, k: rec_pebbles(r, k, "triple"))
    add(out, "rock_marsh_pebble_cluster_gravel", B, "pebble", "wet gravel heap", ["pebble", "heap"], 30, 23, 2,
        lambda r, k: rec_pebbles(r, k, "heap"))
    add(out, "rock_marsh_pebble_mossy", B, "pebble", "mossy bog cobbles", ["pebble", "moss"], 25, 23, 2,
        lambda r, k: rec_pebbles(r, k, "big_small", cap_main=moss_cap(k, 0.18, 1)))
    add(out, "rock_marsh_small_01", B, "small", "angular marsh stone", ["small", "angular"], 32, 28, 3,
        lambda r, k: rec_small(r, k))
    add(out, "rock_marsh_small_mossy", B, "small", "moss-draped marsh stone", ["small", "moss"], 34, 30, 3,
        lambda r, k: rec_small(r, k, cap_main=moss_cap(k, 0.2, 3), patch=True))
    add(out, "rock_marsh_small_cracked", B, "small", "cracked marsh rock", ["small", "cracked"], 36, 29, 3,
        lambda r, k: rec_small(r, k, crack=True, top_scale=0.82, patch=True))
    add(out, "rock_marsh_small_half_sunk", B, "small", "half-submerged bog stone", ["small", "sunken"], 38, 26, 3,
        lambda r, k: rec_small(r, k, stepping=True, patch=True))
    add(out, "rock_marsh_boulder_01", B, "boulder", "chunky marsh boulder", ["boulder", "faceted"], 46, 42, 4,
        lambda r, k: rec_boulder(r, k))
    add(out, "rock_marsh_boulder_mossy", B, "boulder", "bog-moss boulder", ["boulder", "moss"], 50, 44, 4,
        lambda r, k: rec_boulder(r, k, cap_main=moss_cap(k, 0.19, 3), patch=True,
                                 comp_cap=moss_cap(k, 0.2, 2)))
    add(out, "rock_marsh_boulder_split", B, "boulder", "clefted marsh boulder", ["boulder", "split"], 54, 44, 4,
        lambda r, k: rec_split(r, k, patch=True))
    add(out, "rock_marsh_boulder_twin", B, "boulder", "twin bog boulders", ["boulder", "twin"], 58, 46, 4,
        lambda r, k: rec_boulder(r, k, comp=2, patch=True, cap_main=moss_cap(k, 0.16, 2)))
    add(out, "rock_marsh_outcrop_ledges", B, "outcrop", "two-tier soggy ledge", ["outcrop", "ledges"], 74, 50, 4,
        lambda r, k: rec_ledges(r, k, tiers=2, cap_main=moss_cap(k, 0.18, 3), patch=True))
    add(out, "rock_marsh_outcrop_shelf", B, "outcrop", "low mossy marsh shelf", ["outcrop", "shelf"], 78, 46, 4,
        lambda r, k: rec_ledges(r, k, shelf=True, cap_main=moss_cap(k, 0.16, 3), patch=True))
    add(out, "rock_marsh_outcrop_bog_bed", B, "outcrop", "reed-lined bog rock bed", ["outcrop", "bed"], 72, 46, 4,
        lambda r, k: rec_ledges(r, k, moss_bed=True, cap_main=moss_cap(k, 0.18, 3), patch=True))
    add(out, "rock_marsh_spire_menhir", B, "spire", "overgrown bog menhir", ["spire", "menhir"], 46, 80, 3,
        lambda r, k: rec_menhir(r, k, cap_main=moss_cap(k, 0.17, 3), patch=True))
    add(out, "rock_marsh_spire_leaning", B, "spire", "leaning drowned spire", ["spire", "leaning"], 52, 92, 3,
        lambda r, k: rec_spire(r, k, "stacked", cap_main=moss_cap(k, 0.2, 3), patch=True))
    add(out, "rock_marsh_giant_hero", B, "giant", "giant marsh boulder", ["giant", "hero"], 106, 94, 4,
        lambda r, k: rec_hero(r, k, variant="bluff", patch=True,
                                 cap_main=moss_cap(k, 0.14, 3), comp_cap=moss_cap(k, 0.2, 2)))
    add(out, "rock_marsh_giant_tor", B, "giant", "moss-drenched marsh tor", ["giant", "tor"], 116, 102, 5,
        lambda r, k: rec_tor(r, k, variant="lean", cap_main=moss_cap(k, 0.16, 3), patch=True, cracks=2))
    add(out, "rock_marsh_giant_arch", B, "giant", "overgrown marsh arch", ["giant", "arch"], 122, 98, 5,
        lambda r, k: rec_arch(r, k, style="marsh", cap_main=moss_cap(k, 0.18, 3), patches=True, vines=4))


def biome_savanna(out: list) -> None:
    B = "SunlitSavanna"
    add(out, "rock_savanna_pebble_01", B, "pebble", "twin sun-bleached cobbles", ["pebble", "pair"], 26, 21, 2,
        lambda r, k: rec_pebbles(r, k, "pair"))
    add(out, "rock_savanna_pebble_02", B, "pebble", "three dry shards", ["pebble", "triple"], 28, 22, 2,
        lambda r, k: rec_pebbles(r, k, "triple"))
    add(out, "rock_savanna_pebble_cluster_gravel", B, "pebble", "ochre gravel heap", ["pebble", "heap"], 29, 23, 2,
        lambda r, k: rec_pebbles(r, k, "heap"))
    add(out, "rock_savanna_pebble_grass", B, "pebble", "grass-tufted cobbles", ["pebble", "grass"], 26, 23, 2,
        lambda r, k: rec_pebbles(r, k, "big_small", cap_main=moss_cap(k, 0.16, 1),
                                 extra_ops=[grass_op(k, -0.42, 0.0, 4, 0.3, 2, -0.5)]))
    add(out, "rock_savanna_small_01", B, "small", "angular savanna stone", ["small", "angular"], 32, 28, 3,
        lambda r, k: rec_small(r, k))
    add(out, "rock_savanna_small_grass", B, "small", "grass-skirted stone", ["small", "grass"], 34, 30, 3,
        lambda r, k: rec_small(r, k, top_scale=0.82, patch=True,
                               extra_ops=[grass_op(k, 0.34, 0.0, 5, 0.26, 2, 0.7)]))
    add(out, "rock_savanna_small_cracked", B, "small", "sun-cracked stone", ["small", "cracked"], 36, 29, 3,
        lambda r, k: rec_small(r, k, crack=True, patch=True))
    add(out, "rock_savanna_small_stepping", B, "small", "dry stepping slab", ["small", "slab"], 40, 24, 3,
        lambda r, k: rec_small(r, k, stepping=True, patch=True,
                               extra_ops=[grass_op(k, 0.38, 0.0, 4, 0.24, 2, 0.6)]))
    add(out, "rock_savanna_boulder_01", B, "boulder", "chunky savanna boulder", ["boulder", "faceted"], 46, 42, 4,
        lambda r, k: rec_boulder(r, k))
    add(out, "rock_savanna_boulder_grass", B, "boulder", "dry-grass boulder", ["boulder", "grass"], 50, 44, 4,
        lambda r, k: rec_boulder(r, k, cap_main=moss_cap(k, 0.14, 2), patch=True,
                                 comp_cap=moss_cap(k, 0.16, 1), dust=True))
    add(out, "rock_savanna_boulder_split", B, "boulder", "sun-split boulder", ["boulder", "split"], 54, 44, 4,
        lambda r, k: rec_split(r, k, dust=True, patch=True))
    add(out, "rock_savanna_boulder_twin", B, "boulder", "twin savanna boulders", ["boulder", "twin"], 58, 46, 4,
        lambda r, k: rec_boulder(r, k, comp=2, patch=True, cap_main=moss_cap(k, 0.14, 1),
                                 extra_ops=[grass_op(k, -0.44, 0.0, 5, 0.2, 2, -0.6)]))
    add(out, "rock_savanna_outcrop_ledges", B, "outcrop", "dry three-tier ledge", ["outcrop", "ledges"], 74, 50, 4,
        lambda r, k: rec_ledges(r, k, tiers=3, cap_main=moss_cap(k, 0.14, 2), dust=True, patch=True))
    add(out, "rock_savanna_outcrop_shelf", B, "outcrop", "sun-baked shelf slab", ["outcrop", "shelf"], 78, 46, 4,
        lambda r, k: rec_ledges(r, k, shelf=True, dust=True, patch=True))
    add(out, "rock_savanna_outcrop_grass_bed", B, "outcrop", "grass-fringed rock bed", ["outcrop", "bed"], 72, 46, 4,
        lambda r, k: rec_ledges(r, k, moss_bed=True, cap_main=moss_cap(k, 0.14, 2), patch=True, dust=True,
                                extra_ops=[grass_op(k, -0.42, 0.0, 5, 0.22, 3, -0.7),
                                           grass_op(k, 0.38, 0.0, 5, 0.22, 3, 0.8)]))
    add(out, "rock_savanna_spire_menhir", B, "spire", "sun-bleached menhir", ["spire", "menhir"], 46, 80, 3,
        lambda r, k: rec_menhir(r, k, cap_main=moss_cap(k, 0.13, 2), patch=True, dust=True))
    add(out, "rock_savanna_spire_notched", B, "spire", "notched savanna pinnacle", ["spire", "notched"], 52, 92, 3,
        lambda r, k: rec_spire(r, k, "stacked", cap_main=moss_cap(k, 0.15, 2), patch=True, dust=True))
    add(out, "rock_savanna_giant_hero", B, "giant", "giant savanna boulder", ["giant", "hero"], 106, 94, 5,
        lambda r, k: rec_hero(r, k, variant="boss", patch=True, dust=True,
                                 cap_main=moss_cap(k, 0.11, 3), comp_cap=moss_cap(k, 0.18, 2)))
    add(out, "rock_savanna_giant_kopje", B, "giant", "giant savanna kopje", ["giant", "kopje"], 116, 102, 5,
        lambda r, k: rec_tor(r, k, variant="kopje", comp_cap=moss_cap(k, 0.16, 2), cap_main=moss_cap(k, 0.13, 2), patch=True, cracks=2, dust=True,
                             extra_ops=[grass_op(k, -0.44, 0.0, 5, 0.12, 3, -0.7)]))
    add(out, "rock_savanna_giant_tor", B, "giant", "split-top savanna tor", ["giant", "tor"], 118, 104, 5,
        lambda r, k: rec_tor(r, k, variant="stepped", cap_main=moss_cap(k, 0.13, 2), patch=False, dust=True, cracks=2))


def biome_desert(out: list) -> None:
    B = "SunbakedDesert"
    add(out, "rock_desert_pebble_01", B, "pebble", "twin sandstone cobbles", ["pebble", "pair"], 26, 21, 2,
        lambda r, k: rec_pebbles(r, k, "pair"))
    add(out, "rock_desert_pebble_02", B, "pebble", "three canyon shards", ["pebble", "triple"], 28, 22, 2,
        lambda r, k: rec_pebbles(r, k, "triple"))
    add(out, "rock_desert_pebble_cluster_gravel", B, "pebble", "desert gravel heap", ["pebble", "heap"], 30, 23, 2,
        lambda r, k: rec_pebbles(r, k, "heap",
                                 extra_ops=[dust_op(k, 0.0, -0.16, 0.34, 0.12, count=3, cap_name="sand")]))
    add(out, "rock_desert_pebble_red", B, "pebble", "red sandstone chips", ["pebble", "red"], 25, 22, 2,
        lambda r, k: rec_pebbles(r, k, "big_small",
                                 extra_ops=[dust_op(k, 0.0, -0.2, 0.3, 0.12, count=3, cap_name="sand")]))
    add(out, "rock_desert_small_01", B, "small", "angular desert stone", ["small", "angular"], 32, 28, 3,
        lambda r, k: rec_small(r, k, extra_ops=[dust_op(k, 0.0, -0.6, 0.24, 0.1, count=4, cap_name="sand")]))
    add(out, "rock_desert_small_red", B, "small", "red sandstone block", ["small", "red"], 36, 30, 3,
        lambda r, k: rec_small(r, k, top_scale=0.8, ramp="alt",
                               extra_ops=[dust_op(k, 0.0, -0.66, 0.24, 0.1, count=4, cap_name="sand")]))
    add(out, "rock_desert_small_cracked", B, "small", "sun-cracked sandstone", ["small", "cracked"], 36, 29, 3,
        lambda r, k: rec_small(r, k, crack=True, patch=True))
    add(out, "rock_desert_small_stepping", B, "small", "flat desert stepping slab", ["small", "slab"], 40, 24, 3,
        lambda r, k: rec_small(r, k, stepping=True,
                               strata_spec={"band_h": 0.22, "pattern": (0, -1, 0, 1), "fy0": 0.5}))
    add(out, "rock_desert_boulder_01", B, "boulder", "chunky sandstone boulder", ["boulder", "faceted"], 46, 42, 4,
        lambda r, k: rec_boulder(r, k, strata_spec={"band_h": 0.18, "pattern": (0, -1, 0, 1)}))
    add(out, "rock_desert_boulder_red", B, "boulder", "red sandstone boulder", ["boulder", "red"], 52, 44, 4,
        lambda r, k: rec_boulder(r, k, ramp="alt", dust=True, patch=True,
                                 strata_spec={"band_h": 0.18, "pattern": (0, -1, 1, 0, -1)}))
    add(out, "rock_desert_boulder_split", B, "boulder", "sun-split sandstone boulder", ["boulder", "split"], 54, 44, 4,
        lambda r, k: rec_split(r, k, dust=True, patch=True))
    add(out, "rock_desert_boulder_twin", B, "boulder", "twin desert boulders", ["boulder", "twin"], 58, 46, 4,
        lambda r, k: rec_boulder(r, k, comp=2, dust=True, patch=True))
    add(out, "rock_desert_strata_bed", B, "outcrop", "layered sandstone bed", ["outcrop", "strata"], 76, 50, 4,
        lambda r, k: rec_ledges(r, k, tiers=4, strata_pat=(0, -1, 0, 1, 0), dust=True, patch=True,
                                extra_ops=[dust_op(k, 0.0, -0.3, 0.36, 0.1, count=6, cap_name="sand")]))
    add(out, "rock_desert_strata_arch", B, "outcrop", "weathered sandstone window arch", ["outcrop", "arch"], 80, 54, 4,
        lambda r, k: rec_arch(r, k, style="desert", narrow=True, cap_main=None, strata_pat=(0, -1, 0, 1), dust=True, feet=True))
    add(out, "rock_desert_shelf_slab", B, "outcrop", "wide desert shelf slab", ["outcrop", "shelf"], 78, 44, 4,
        lambda r, k: rec_ledges(r, k, shelf=True, strata_pat=(0, -1, 0, 1, 0), dust=True, patch=True))
    add(out, "rock_desert_hoodoo_tall", B, "spire", "tall desert hoodoo", ["spire", "hoodoo"], 50, 98, 3,
        lambda r, k: rec_spire(r, k, "hoodoo", cap_main=moss_cap(k, 0.14, 1), strata_pat=(0, -1, 0, 1, 0), dust=True,
                               patch=False))
    add(out, "rock_desert_spire_banded", B, "spire", "banded sandstone pinnacle", ["spire", "banded"], 58, 100, 3,
        lambda r, k: rec_spire(r, k, "stacked", cap_main=None, strata_pat=(0, -1, 1, 0, -1), dust=True, patch=False))
    add(out, "rock_desert_mesa_giant", B, "giant", "terraced desert mesa", ["giant", "mesa"], 124, 87, 5,
        lambda r, k: rec_ledges(r, k, tiers=4, strata_pat=(0, -1, 0, 1, 0), cap_main=moss_cap(k, 0.12, 1), dust=True,
                                patch=False, comp=True,
                                extra_ops=[dust_op(k, 0.0, -0.24, 0.4, 0.12, count=8, cap_name="sand")]))
    add(out, "rock_desert_butte_giant", B, "giant", "steep-sided sandstone butte", ["giant", "butte"], 112, 104, 5,
        lambda r, k: rec_spire(r, k, "hoodoo", cap_main=None, strata_pat=(0, -1, 0, 1, 0), dust=True, patch=False,
                               crack=True))
    add(out, "rock_desert_canyon_arch", B, "giant", "giant red canyon arch", ["giant", "arch"], 124, 96, 5,
        lambda r, k: rec_arch(r, k, style="desert", cap_main=None, strata_pat=(0, -1, 0, 1, 0), ramp_legs=("alt", "base"),
                              dust=True, patches=False, vines=0, feet=True))


def biome_rainforest(out: list) -> None:
    B = "Rainforest"
    add(out, "rock_rainforest_pebble_01", B, "pebble", "twin jungle cobbles", ["pebble", "pair"], 26, 21, 2,
        lambda r, k: rec_pebbles(r, k, "pair", extra_ops=[patch_op(k, 0.02, -0.62, 0.12, 0.09, deep=True)]))
    add(out, "rock_rainforest_pebble_02", B, "pebble", "three mossy shards", ["pebble", "triple"], 28, 22, 2,
        lambda r, k: rec_pebbles(r, k, "triple"))
    add(out, "rock_rainforest_pebble_cluster_gravel", B, "pebble", "mossy gravel heap", ["pebble", "heap"], 30, 23, 2,
        lambda r, k: rec_pebbles(r, k, "heap",
                                 extra_ops=[patch_op(k, 0.02, -0.64, 0.13, 0.09, deep=True)]))
    add(out, "rock_rainforest_pebble_mossy", B, "pebble", "moss-capped jungle cobbles", ["pebble", "moss"], 25, 23, 2,
        lambda r, k: rec_pebbles(r, k, "big_small", cap_main=moss_cap(k, 0.18, 2)))
    add(out, "rock_rainforest_small_01", B, "small", "angular jungle stone", ["small", "angular"], 32, 28, 3,
        lambda r, k: rec_small(r, k))
    add(out, "rock_rainforest_small_mossy", B, "small", "moss-blanketed stone", ["small", "moss"], 34, 30, 3,
        lambda r, k: rec_small(r, k, cap_main=moss_cap(k, 0.18, 2), patch=True))
    add(out, "rock_rainforest_small_cracked", B, "small", "cracked jungle rock", ["small", "cracked"], 36, 29, 3,
        lambda r, k: rec_small(r, k, crack=True, top_scale=0.82, patch=True))
    add(out, "rock_rainforest_small_vine", B, "small", "vine-draped stone", ["small", "vine"], 36, 30, 3,
        lambda r, k: rec_small(r, k, top_scale=0.82, cap_main=moss_cap(k, 0.16, 2), patch=True,
                               extra_ops=[vine_op(k, -0.26, -0.6, 0.5)]))
    add(out, "rock_rainforest_boulder_01", B, "boulder", "chunky jungle boulder", ["boulder", "faceted"], 46, 42, 4,
        lambda r, k: rec_boulder(r, k, top_scale=0.78, patch=True))
    add(out, "rock_rainforest_boulder_mossy", B, "boulder", "lush mossy boulder", ["boulder", "moss"], 50, 44, 4,
        lambda r, k: rec_boulder(r, k, cap_main=moss_cap(k, 0.17, 3), patch=True,
                                 comp_cap=moss_cap(k, 0.18, 2)))
    add(out, "rock_rainforest_boulder_split", B, "boulder", "clefted jungle boulder", ["boulder", "split"], 54, 44, 4,
        lambda r, k: rec_split(r, k, patch=True))
    add(out, "rock_rainforest_boulder_vine", B, "boulder", "vine-draped boulder", ["boulder", "vine"], 56, 46, 4,
        lambda r, k: rec_boulder(r, k, comp=1, cap_main=moss_cap(k, 0.15, 3), patch=True, vine=2))
    add(out, "rock_rainforest_outcrop_ledges", B, "outcrop", "mossy karst ledge", ["outcrop", "ledges"], 74, 50, 4,
        lambda r, k: rec_ledges(r, k, tiers=3, cap_main=moss_cap(k, 0.17, 3), patch=True))
    add(out, "rock_rainforest_outcrop_shelf", B, "outcrop", "overgrown jungle shelf", ["outcrop", "shelf"], 78, 46, 4,
        lambda r, k: rec_ledges(r, k, shelf=True, cap_main=moss_cap(k, 0.16, 3), patch=True))
    add(out, "rock_rainforest_outcrop_moss_bed", B, "outcrop", "thick-moss rock bed", ["outcrop", "bed"], 72, 46, 4,
        lambda r, k: rec_ledges(r, k, moss_bed=True, cap_main=moss_cap(k, 0.18, 3), patch=True))
    add(out, "rock_rainforest_spire_karst", B, "spire", "moss-draped karst tower", ["spire", "karst"], 56, 98, 3,
        lambda r, k: rec_spire(r, k, "karst", cap_main=moss_cap(k, 0.14, 4), vines=2, patch=True))
    add(out, "rock_rainforest_spire_karst_twin", B, "spire", "leaning twin karst pinnacle", ["spire", "karst"], 62, 98, 3,
        lambda r, k: rec_spire(r, k, "karst", cap_main=moss_cap(k, 0.14, 4), vines=3, patch=True))
    add(out, "rock_rainforest_giant_karst", B, "giant", "giant karst tower", ["giant", "karst"], 104, 122, 5,
        lambda r, k: rec_spire(r, k, "karst", cap_main=moss_cap(k, 0.14, 5), vines=4, patch=True, crack=True))
    add(out, "rock_rainforest_giant_arch", B, "giant", "moss-draped jungle arch", ["giant", "arch"], 122, 100, 5,
        lambda r, k: rec_arch(r, k, style="rainforest", cap_main=moss_cap(k, 0.16, 4), patches=True, vines=4))
    add(out, "rock_rainforest_giant_tor", B, "giant", "vine-wrapped jungle tor", ["giant", "tor"], 118, 104, 5,
        lambda r, k: rec_tor(r, k, variant="karst_tor", cap_main=moss_cap(k, 0.16, 4), patch=True, cracks=2, vines=3))


def biome_highland(out: list) -> None:
    B = "HighlandRock"
    add(out, "rock_highland_pebble_01", B, "pebble", "twin granite cobbles", ["pebble", "pair"], 26, 21, 2,
        lambda r, k: rec_pebbles(r, k, "pair"))
    add(out, "rock_highland_pebble_02", B, "pebble", "three granite shards", ["pebble", "triple"], 28, 22, 2,
        lambda r, k: rec_pebbles(r, k, "triple"))
    add(out, "rock_highland_pebble_cluster_gravel", B, "pebble", "granite scree heap", ["pebble", "heap"], 29, 23, 2,
        lambda r, k: rec_pebbles(r, k, "heap"))
    add(out, "rock_highland_pebble_lichen", B, "pebble", "lichen-flecked cobbles", ["pebble", "lichen"], 26, 23, 2,
        lambda r, k: rec_pebbles(r, k, "big_small", cap_main=moss_cap(k, 0.18, 1)))
    add(out, "rock_highland_small_01", B, "small", "angular granite stone", ["small", "angular"], 32, 28, 3,
        lambda r, k: rec_small(r, k))
    add(out, "rock_highland_small_lichen", B, "small", "lichen-spotted granite", ["small", "lichen"], 34, 30, 3,
        lambda r, k: rec_small(r, k, cap_main=moss_cap(k, 0.16, 2), patch=True))
    add(out, "rock_highland_small_cracked", B, "small", "fractured granite rock", ["small", "cracked"], 36, 29, 3,
        lambda r, k: rec_small(r, k, crack=True, top_scale=0.82, patch=True))
    add(out, "rock_highland_small_stepping", B, "small", "granite stepping slab", ["small", "slab"], 40, 24, 3,
        lambda r, k: rec_small(r, k, stepping=True, patch=True))
    add(out, "rock_highland_boulder_01", B, "boulder", "chunky highland boulder", ["boulder", "faceted"], 46, 42, 4,
        lambda r, k: rec_boulder(r, k, top_scale=0.78, patch=True))
    add(out, "rock_highland_boulder_lichen", B, "boulder", "lichen-mottled boulder", ["boulder", "lichen"], 50, 44, 4,
        lambda r, k: rec_boulder(r, k, cap_main=moss_cap(k, 0.13, 2), patch=True,
                                 comp_cap=moss_cap(k, 0.16, 1)))
    add(out, "rock_highland_boulder_split", B, "boulder", "clefted granite boulder", ["boulder", "split"], 54, 44, 4,
        lambda r, k: rec_split(r, k, patch=True))
    add(out, "rock_highland_boulder_twin", B, "boulder", "twin granite boulders", ["boulder", "twin"], 58, 46, 4,
        lambda r, k: rec_boulder(r, k, comp=2, patch=True, cap_main=moss_cap(k, 0.13, 1)))
    add(out, "rock_highland_outcrop_ledges", B, "outcrop", "two-tier granite ledge", ["outcrop", "ledges"], 74, 50, 4,
        lambda r, k: rec_ledges(r, k, tiers=2, cap_main=moss_cap(k, 0.14, 2), patch=True))
    add(out, "rock_highland_outcrop_shelf", B, "outcrop", "highland rock shelf", ["outcrop", "shelf"], 78, 46, 4,
        lambda r, k: rec_ledges(r, k, shelf=True, patch=True))
    add(out, "rock_highland_outcrop_crag_bed", B, "outcrop", "lichen-crusted crag bed", ["outcrop", "bed"], 72, 46, 4,
        lambda r, k: rec_ledges(r, k, moss_bed=True, cap_main=moss_cap(k, 0.14, 2), patch=True))
    add(out, "rock_highland_spire_monolith", B, "spire", "highland standing monolith", ["spire", "monolith"], 46, 82, 3,
        lambda r, k: rec_menhir(r, k, cap_main=moss_cap(k, 0.13, 2), patch=True, notch=True))
    add(out, "rock_highland_spire_crag", B, "spire", "jagged highland crag", ["spire", "crag"], 56, 96, 3,
        lambda r, k: rec_spire(r, k, "crag", cap_main=moss_cap(k, 0.13, 2), patch=True))
    add(out, "rock_highland_giant_split", B, "giant", "giant split highland boulder", ["giant", "split"], 114, 100, 5,
        lambda r, k: rec_split(r, k, giant=True, comps=2, patch=True))
    add(out, "rock_highland_giant_tor", B, "giant", "angular highland tor", ["giant", "tor"], 116, 102, 5,
        lambda r, k: rec_tor(r, k, variant="cube_tor", cap_main=moss_cap(k, 0.13, 2), patch=True, cracks=2))
    add(out, "rock_highland_giant_crag", B, "giant", "giant highland crag", ["giant", "crag"], 112, 122, 5,
        lambda r, k: rec_spire(r, k, "crag", cap_main=moss_cap(k, 0.14, 3), patch=True))


# ===========================================================================
# Coastal x 18
# ===========================================================================
def coastal(out: list) -> None:
    B = "Coastal"
    add(out, "rock_coastal_pebble_01", B, "pebble", "twin wave-worn cobbles", ["pebble", "pair"], 26, 21, 2,
        lambda r, k: rec_pebbles(r, k, "pair",
                                 extra_ops=[dust_op(k, 0.0, -0.2, 0.3, 0.12, count=3, cap_name="sand")]))
    add(out, "rock_coastal_pebble_02", B, "pebble", "three sea shards", ["pebble", "triple"], 28, 22, 2,
        lambda r, k: rec_pebbles(r, k, "triple"))
    add(out, "rock_coastal_pebble_cobble_heap", B, "pebble", "wave-worn cobble heap", ["pebble", "heap"], 30, 23, 2,
        lambda r, k: rec_pebbles(r, k, "heap",
                                 extra_ops=[barn_op(k, 0.06, -0.12, 0.22, 0.14, count=3),
                                            dust_op(k, 0.0, -0.12, 0.34, 0.14, count=3, cap_name="sand")]))
    add(out, "rock_coastal_small_cobble", B, "small", "rounded shore cobble", ["small", "cobble"], 32, 28, 3,
        lambda r, k: rec_small(r, k, patch=True,
                               extra_ops=[dust_op(k, 0.0, -0.5, 0.24, 0.12, count=4, cap_name="sand")]))
    add(out, "rock_coastal_small_barnacle", B, "small", "barnacle-crusted stone", ["small", "barnacle"], 34, 30, 3,
        lambda r, k: rec_small(r, k, top_scale=0.82, crack=True,
                               extra_ops=[barn_op(k, 0.0, -0.24, 0.36, 0.16, count=8)]))
    add(out, "rock_coastal_small_kelp", B, "small", "kelp-draped shore stone", ["small", "kelp"], 36, 30, 3,
        lambda r, k: rec_small(r, k, patch=True,
                               extra_ops=[kelp_op(k, -0.2, -0.66, 0.55), kelp_op(k, 0.16, -0.6, 0.42),
                                          barn_op(k, 0.1, -0.2, 0.3, 0.12, count=4)]))
    add(out, "rock_coastal_boulder_01", B, "boulder", "chunky sea-worn boulder", ["boulder", "faceted"], 46, 42, 4,
        lambda r, k: rec_boulder(r, k, patch=True, dust=True))
    add(out, "rock_coastal_boulder_tidepool", B, "boulder", "tidepool hollow boulder", ["boulder", "tidepool"], 56, 44, 4,
        lambda r, k: rec_boulder(r, k, top_scale=0.84, jitter=0.085, comp=1, crack=True,
                                 extra_ops=[{"op": "pool", "dx": -0.14, "dy": -0.62, "rx": 0.22, "ry": 0.09,
                                             "cap": "water", "wet": "dark"},
                                            barn_op(k, -0.1, -0.2, 0.36, 0.14, count=8),
                                            kelp_op(k, -0.42, -0.62, 0.36)]))
    add(out, "rock_coastal_boulder_barnacle", B, "boulder", "barnacle-crusted boulder", ["boulder", "barnacle"], 52, 44, 4,
        lambda r, k: rec_boulder(r, k, comp=1, comp_cap=None,
                                 extra_ops=[barn_op(k, -0.16, -0.3, 0.26, 0.2, count=10),
                                            barn_op(k, 0.3, -0.14, 0.18, 0.14, count=5),
                                            dust_op(k, -0.1, -0.64, 0.2, 0.1, count=4, cap_name="sand")]))
    add(out, "rock_coastal_boulder_driftwood", B, "boulder", "driftwood-wedged boulder", ["boulder", "driftwood"], 56, 46, 4,
        lambda r, k: rec_boulder(r, k, comp=1, patch=True,
                                 extra_ops=[{"op": "driftwood", "dx": 0.0, "dy": 0.0, "thickness": 0.1,
                                             "pts": [(-0.42, -0.7), (-0.14, -0.46), (0.14, -0.5), (0.4, -0.26)]},
                                            barn_op(k, 0.08, -0.16, 0.26, 0.12, count=5),
                                            kelp_op(k, -0.28, -0.58, 0.3)]))
    add(out, "rock_coastal_ledge", B, "outcrop", "layered sea ledge", ["outcrop", "ledges"], 76, 50, 4,
        lambda r, k: rec_ledges(r, k, tiers=3, strata_pat=(0, -1, 0, 1, 0), patch=True, dust=True,
                                extra_ops=[barn_op(k, -0.16, -0.14, 0.3, 0.12, count=8),
                                           {"op": "pool", "dx": 0.14, "dy": -0.76, "rx": 0.14, "ry": 0.05,
                                            "cap": "water", "wet": "dark"}]))
    add(out, "rock_coastal_shelf", B, "outcrop", "wave-cut shelf slab", ["outcrop", "shelf"], 80, 46, 4,
        lambda r, k: rec_ledges(r, k, shelf=True, patch=True, dust=True,
                                extra_ops=[barn_op(k, 0.02, -0.14, 0.36, 0.1, count=8),
                                           kelp_op(k, -0.36, -0.6, 0.34)]))
    add(out, "rock_coastal_tide_bed", B, "outcrop", "tidepool rock bed", ["outcrop", "tidepool"], 78, 48, 4,
        lambda r, k: rec_ledges(r, k, moss_bed=True, patch=True, dust=True,
                                extra_ops=[{"op": "pool", "dx": 0.12, "dy": -0.66, "rx": 0.17, "ry": 0.055,
                                            "cap": "water", "wet": "dark"},
                                           {"op": "pool", "dx": -0.26, "dy": -0.36, "rx": 0.13, "ry": 0.045,
                                            "cap": "water_deep", "wet": "dark"},
                                           barn_op(k, 0.0, -0.18, 0.4, 0.12, count=10),
                                           kelp_op(k, -0.4, -0.5, 0.3)]))
    add(out, "rock_coastal_sea_stack_01", B, "spire", "tall limestone sea stack", ["spire", "sea_stack"], 54, 100, 3,
        lambda r, k: rec_spire(r, k, "sea_stack", cap_main=None, strata_pat=(0, -1, 0, 1, 0), crack=True,
                               extra_ops=[barn_op(k, -0.06, -0.2, 0.3, 0.1, count=9),
                                          barn_op(k, 0.12, -0.6, 0.16, 0.06, count=4),
                                          kelp_op(k, -0.28, -0.5, 0.3)]))
    add(out, "rock_coastal_sea_stack_02", B, "spire", "ledged double sea stack", ["spire", "sea_stack"], 60, 100, 3,
        lambda r, k: rec_spire(r, k, "stacked", cap_main=None, strata_pat=(0, -1, 0, 1, 0), crack=True,
                               extra_ops=[barn_op(k, 0.0, -0.24, 0.34, 0.12, count=10),
                                          barn_op(k, -0.06, -0.62, 0.18, 0.06, count=5),
                                          kelp_op(k, 0.2, -0.58, 0.32)]))
    add(out, "rock_coastal_spire_limestone", B, "spire", "slanted limestone pinnacle", ["spire", "pinnacle"], 42, 82, 3,
        lambda r, k: rec_menhir(r, k, cap_main=None, crack=True, notch=True,
                               extra_ops=[barn_op(k, 0.0, -0.18, 0.26, 0.1, count=7)]))
    add(out, "rock_coastal_arch_giant", B, "giant", "giant limestone sea arch", ["giant", "arch"], 124, 98, 5,
        lambda r, k: rec_arch(r, k, style="coastal", cap_main=None, strata_pat=(0, -1, 0, 1, 0), ramp_legs=("base", "alt"),
                              barnacles=True, pool=True, feet=True, crack=True,
                              extra_ops=[kelp_op(k, -0.34, -0.5, 0.34), kelp_op(k, 0.3, -0.48, 0.28)]))
    add(out, "rock_coastal_stack_giant", B, "giant", "massive sea stack islet", ["giant", "sea_stack"], 98, 122, 5,
        lambda r, k: rec_spire(r, k, "sea_stack", cap_main=None, strata_pat=(0, -1, 0, 1, 0), crack=True,
                               extra_ops=[barn_op(k, -0.04, -0.18, 0.4, 0.1, count=12),
                                          barn_op(k, 0.06, -0.5, 0.24, 0.07, count=6),
                                          kelp_op(k, -0.34, -0.54, 0.32), kelp_op(k, 0.34, -0.42, 0.26)]))


# ===========================================================================
# Special x 18 (ores, crystals, landmarks)
# ===========================================================================
def special(out: list) -> None:
    B = "Special"
    V = {
        "iron": [(-0.34, -0.56), (-0.2, -0.66), (-0.08, -0.48), (0.06, -0.56), (0.18, -0.38), (0.3, -0.46)],
        "copper": [(-0.32, -0.38), (-0.2, -0.52), (-0.04, -0.44), (0.08, -0.6), (0.24, -0.5), (0.34, -0.32)],
        "gold": [(-0.36, -0.5), (-0.22, -0.62), (-0.1, -0.46), (0.04, -0.56), (0.16, -0.36), (0.3, -0.44)],
        "silver": [(-0.34, -0.62), (-0.22, -0.46), (-0.06, -0.54), (0.08, -0.42), (0.2, -0.56), (0.34, -0.44)],
        "coal": [(-0.34, -0.46), (-0.2, -0.58), (-0.06, -0.44), (0.1, -0.54), (0.24, -0.4), (0.34, -0.5)],
        "amber_quartz": [(-0.32, -0.54), (-0.18, -0.62), (-0.06, -0.48), (0.08, -0.56), (0.22, -0.42)],
    }
    add(out, "ore_iron_outcrop", B, "outcrop", "rust-seamed iron slab outcrop", ["ore", "iron"], 62, 54, 4,
        lambda r, k: rec_ore(r, k, "iron", host="host", host_kind="prism5", host_w=0.78, host_h=0.94,
                             host_aspect=(0.94, 0.82, 1.18), host_top_scale=0.72, host_yaw=0.26,
                             vein_pts=V["iron"], chunks=2, dust=True,
                             extra_veins=[{"pts": [(-0.3, -0.24), (-0.18, -0.14), (-0.04, -0.2), (0.1, -0.12)],
                                           "glints": 2}]))
    add(out, "ore_copper_outcrop", B, "outcrop", "domed copper mound outcrop", ["ore", "copper"], 66, 52, 4,
        lambda r, k: rec_ore(r, k, "copper", host="host", host_kind="dodeca", host_w=0.92, host_h=0.86,
                             host_aspect=(1.08, 0.84, 0.74), vein_pts=V["copper"], chunks=2, patina=True,
                             crack=False,
                             extra_veins=[{"pts": [(-0.28, -0.72), (-0.16, -0.6), (-0.02, -0.66), (0.1, -0.56)],
                                           "glints": 2}]))
    add(out, "ore_gold_outcrop", B, "outcrop", "broad gold boulder outcrop", ["ore", "gold"], 64, 54, 4,
        lambda r, k: rec_ore(r, k, "gold", host="host", host_kind="hull", host_w=0.92, host_h=0.9,
                             vein_pts=V["gold"], chunks=3, dust=True,
                             extra_veins=[{"pts": [(0.02, -0.62), (0.1, -0.72), (0.24, -0.66)],
                                           "glints": 2}]))
    add(out, "ore_silver_outcrop", B, "outcrop", "low silver shelf outcrop", ["ore", "silver"], 68, 52, 4,
        lambda r, k: rec_ore(r, k, "silver", host="host_dark", host_kind="cube", host_w=0.6, host_h=0.5,
                             host_dx=-0.12, host_dy=-0.3, host_aspect=(1.1, 0.84, 0.76), host_top_scale=0.82,
                             host_yaw=0.22, vein_pts=V["silver"], chunks=3,
                             second_host={"w": 0.94, "h": 0.5, "kind": "cube", "dx": 0.02, "ramp": "alt",
                                          "strata": {"band_h": 0.24, "pattern": (0, -1, 0, 1), "fy0": 0.5}},
                             extra_veins=[{"dx": 0.0, "dy": 0.0,
                                           "pts": [(-0.3, -0.24), (-0.16, -0.16), (-0.02, -0.22), (0.15, -0.14),
                                                   (0.3, -0.18)], "glints": 2}]))
    add(out, "ore_coal_outcrop", B, "outcrop", "clefted coal-seam block", ["ore", "coal"], 64, 52, 4,
        lambda r, k: rec_ore(r, k, "coal", host="host", host_kind="cube", host_w=0.84, host_h=0.94,
                             host_aspect=(1.0, 0.84, 0.9), host_top_scale=0.8, host_yaw=0.24,
                             host_carve={"fx": 0.52, "fy0": 0.05, "fy1": 0.55, "top_w": 0.12,
                                         "bottom_w": 0.03, "wob": 1.1},
                             vein_pts=V["coal"], chunks=3, dust=True, vein_width=3,
                             extra_veins=[{"pts": [(0.16, -0.42), (0.26, -0.28), (0.32, -0.16)],
                                           "glints": 2, "width": 2}]))
    add(out, "ore_amber_quartz_outcrop", B, "outcrop", "amber quartz crystal outcrop", ["ore", "amber_quartz"], 64, 56, 4,
        lambda r, k: rec_crystal(r, k, "amber_quartz", host="host", host_kind="cube", host_w=0.84, host_h=0.34,
                                 crystals=[{"dx": -0.2, "dy": -0.3, "w": 0.16, "h": 0.44, "kind": "crystal6", "lean": -0.2},
                                           {"dx": 0.02, "dy": -0.34, "w": 0.2, "h": 0.62, "kind": "crystal6", "lean": 0.04},
                                           {"dx": 0.22, "dy": -0.28, "w": 0.14, "h": 0.4, "kind": "crystal4", "lean": 0.25},
                                           {"dx": -0.34, "dy": -0.24, "w": 0.12, "h": 0.3, "kind": "crystal4", "lean": -0.35}],
                                 front=[{"dx": 0.36, "w": 0.26, "h": 0.3, "ramp": "ore_amber"}],
                                 after=[{"op": "vein", "dx": 0.0, "dy": 0.0, "host": "host", "ore": "amber_quartz",
                                         "pts": [(-0.3, -0.2), (-0.14, -0.16), (0.0, -0.22), (0.16, -0.14)], "width": 2,
                                         "glints": 2}],
                                 patch=True, dust=True))

    # ---- crystals & geodes ----
    add(out, "crystal_amethyst", B, "boulder", "amethyst cluster boulder", ["crystal", "amethyst"], 56, 50, 4,
        lambda r, k: rec_crystal(r, k, "amethyst", host="host_dark", host_kind="dodeca", host_w=0.86, host_h=0.5,
                                 crystals=[{"dx": -0.24, "dy": -0.36, "w": 0.16, "h": 0.34, "kind": "crystal6", "lean": -0.28},
                                           {"dx": -0.04, "dy": -0.42, "w": 0.2, "h": 0.52, "kind": "crystal6", "lean": -0.04},
                                           {"dx": 0.16, "dy": -0.36, "w": 0.15, "h": 0.36, "kind": "crystal6", "lean": 0.22},
                                           {"dx": 0.3, "dy": -0.3, "w": 0.12, "h": 0.24, "kind": "crystal4", "lean": 0.4}],
                                 front=[{"dx": -0.36, "w": 0.24, "h": 0.26}, {"dx": 0.36, "w": 0.22, "h": 0.24, "ramp": "host"}],
                                 patch=True))
    add(out, "crystal_cyan_arcane", B, "spire", "arcane cyan crystal spire", ["crystal", "cyan_arcane"], 62, 98, 3,
        lambda r, k: rec_crystal(r, k, "cyan_arcane", host="host_dark", host_kind="dodeca", host_w=0.84, host_h=0.34,
                                 crystals=[{"dx": -0.2, "dy": -0.22, "w": 0.18, "h": 0.56, "kind": "crystal6", "lean": -0.24},
                                           {"dx": 0.0, "dy": -0.26, "w": 0.22, "h": 0.72, "kind": "crystal6", "lean": -0.04},
                                           {"dx": 0.18, "dy": -0.22, "w": 0.14, "h": 0.46, "kind": "crystal6", "lean": 0.22},
                                           {"dx": -0.34, "dy": -0.18, "w": 0.12, "h": 0.32, "kind": "crystal4", "lean": -0.4},
                                           {"dx": 0.32, "dy": -0.16, "w": 0.1, "h": 0.28, "kind": "crystal4", "lean": 0.45}],
                                 front=[{"dx": 0.36, "w": 0.24, "h": 0.22, "ramp": "host", "glint": {"color": (220, 240, 246), "count": 1}}],
                                 patch=True, dust=True))
    add(out, "crystal_emerald", B, "giant", "giant twin-host emerald cluster", ["crystal", "emerald"], 96, 104, 5,
        lambda r, k: rec_crystal(r, k, "emerald", host="host_dark", host_kind="dodeca", host_w=0.56, host_h=0.34,
                                 crystals=[{"dx": -0.3, "dy": -0.2, "w": 0.14, "h": 0.44, "kind": "crystal6", "lean": -0.3},
                                           {"dx": -0.14, "dy": -0.24, "w": 0.17, "h": 0.68, "kind": "crystal6", "lean": -0.1},
                                           {"dx": 0.02, "dy": -0.22, "w": 0.14, "h": 0.4, "kind": "crystal4", "lean": 0.12},
                                           {"dx": 0.22, "dy": -0.2, "w": 0.16, "h": 0.56, "kind": "crystal6", "lean": 0.22},
                                           {"dx": 0.36, "dy": -0.18, "w": 0.12, "h": 0.34, "kind": "crystal4", "lean": 0.4}],
                                 front=[{"dx": 0.32, "w": 0.34, "h": 0.34, "kind": "dodeca", "ramp": "host", "dy": 0.0},
                                        {"dx": -0.38, "w": 0.24, "h": 0.3, "ramp": "host", "dy": 0.0}],
                                 patch=True))
    add(out, "crystal_sapphire_ice", B, "spire", "sapphire ice crystal spire", ["crystal", "sapphire_ice"], 60, 96, 3,
        lambda r, k: rec_crystal(r, k, "sapphire_ice", host="host_dark", host_kind="icosa", host_w=0.82, host_h=0.36,
                                 crystals=[{"dx": -0.24, "dy": -0.24, "w": 0.16, "h": 0.44, "kind": "crystal6", "lean": -0.26},
                                           {"dx": -0.05, "dy": -0.28, "w": 0.2, "h": 0.68, "kind": "crystal6", "lean": -0.02},
                                           {"dx": 0.14, "dy": -0.24, "w": 0.17, "h": 0.52, "kind": "crystal6", "lean": 0.18},
                                           {"dx": 0.3, "dy": -0.2, "w": 0.12, "h": 0.3, "kind": "crystal4", "lean": 0.38}],
                                 front=[{"dx": -0.36, "w": 0.24, "h": 0.26, "ramp": "host"}],
                                 patch=False, dust=True,
                                 after=[dust_op(k, 0.0, -0.2, 0.3, 0.1, count=5, cap_name="snow")]))
    add(out, "crystal_ruby", B, "boulder", "ruby cluster boulder", ["crystal", "ruby"], 56, 50, 4,
        lambda r, k: rec_crystal(r, k, "ruby", host="host_dark", host_kind="cube", host_w=0.88, host_h=0.5,
                                 crystals=[{"dx": -0.22, "dy": -0.36, "w": 0.15, "h": 0.36, "kind": "crystal6", "lean": -0.26},
                                           {"dx": -0.02, "dy": -0.42, "w": 0.19, "h": 0.5, "kind": "crystal6", "lean": 0.02},
                                           {"dx": 0.18, "dy": -0.36, "w": 0.16, "h": 0.38, "kind": "crystal6", "lean": 0.24},
                                           {"dx": -0.34, "dy": -0.3, "w": 0.11, "h": 0.24, "kind": "crystal4", "lean": -0.4}],
                                 front=[{"dx": 0.34, "w": 0.26, "h": 0.26, "ramp": "host"}],
                                 patch=True, dust=True))
    add(out, "geode_quartz", B, "boulder", "open quartz geode boulder", ["geode", "quartz"], 58, 52, 4,
        lambda r, k: rec_geode(r, k, host="host", host_kind="cube", host_w=0.9, host_h=0.9, top_scale=0.82,
                               mouth=[{"dx": -0.04, "dy": -0.5, "rx": 0.33, "ry": 0.23, "ramp": "geode_quartz"}],
                               front=[{"dx": 0.37, "w": 0.24, "h": 0.26, "ramp": "host_dark"}],
                               after=[{"op": "crystal", "dx": -0.38, "dy": -0.02, "w": 0.13, "h": 0.34,
                                       "ramp": "geode_quartz", "kind": "crystal4", "lean": -0.3},
                                      {"op": "crystal", "dx": 0.28, "dy": -0.02, "w": 0.11, "h": 0.24,
                                       "ramp": "geode_quartz", "kind": "crystal4", "lean": 0.35}],
                               dust=True))

    # ---- landmarks ----
    moss_top = cap("moss", core=0.075, drips=1, plateau=0.16)
    moss_small = cap("moss", core=0.11, drips=1, plateau=0.14)
    # (dx, w, h, ramp, cap) -- columns drawn back to front; caps only on flat hex tops
    cols = [
        (0.32, 0.16, 0.60, "basalt_light", None),
        (0.02, 0.20, 0.80, "basalt", moss_top),
        (-0.32, 0.15, 0.56, "basalt_light", None),
        (0.44, 0.14, 0.44, "basalt", None),
        (-0.14, 0.19, 0.98, "basalt_light", None),
        (-0.44, 0.13, 0.38, "basalt", moss_small),
        (0.20, 0.18, 0.68, "basalt", None),
        (-0.30, 0.17, 0.34, "basalt", None),
        (0.04, 0.21, 0.48, "basalt_light", moss_small),
    ]
    basalt_pieces = [
        P(w, h, "prism6", dx=dx, dy=0.0, aspect=(1.0, 0.9, 2.2), jitter=0.03, top_scale=0.96,
          yaw=0.5 + 0.11 * i, ramp=rp, sep=i > 0,
          **({"cap": cp} if cp else {}))
        for i, (dx, w, h, rp, cp) in enumerate(cols)
    ]
    # loose fallen hex rubble tucked at the base
    basalt_pieces.append(P(0.22, 0.24, "prism6", dx=-0.374, dy=0.0, aspect=(1.0, 0.9, 1.3), jitter=0.04,
                           top_scale=0.94, yaw=0.2, ramp="basalt_light", sep=True))
    basalt_pieces.append(P(0.18, 0.2, "prism6", dx=0.36, dy=0.0, aspect=(1.0, 0.9, 1.2), jitter=0.04,
                           top_scale=0.94, yaw=0.7, ramp="basalt", sep=True))
    add(out, "landmark_basalt_columns", B, "giant", "basalt column colonnade", ["landmark", "basalt"], 114, 86, 5,
        lambda r, k: (basalt_pieces, [
            crack_op(k, 0.2, -0.42, 0.22, branch=True, wide=True),
            crack_op(k, -0.14, -0.3, 0.18, branch=False),
            dust_op(k, 0.0, -0.66, 0.32, 0.12, count=6, cap_name="sand"),
            foot_patch_op(k, -0.12, dy=-0.035, rx=0.1, ry=0.05),
            foot_patch_op(k, 0.28, dy=-0.03, rx=0.08, ry=0.045, cap_name="moss"),
            patch_op(k, -0.14, -0.86, 0.11, 0.05, deep=False),
        ]))
    add(out, "landmark_lava_boulder", B, "boulder", "glowing lava-cracked boulder", ["landmark", "lava"], 62, 52, 4,
        lambda r, k: rec_lava(r, k, host_w=0.72, host_h=0.94,
                              front=[{"dx": 0.36, "w": 0.28, "h": 0.34, "kind": "hull"}],
                              paths=[[(-0.28, -0.56), (-0.16, -0.66), (-0.06, -0.5), (0.04, -0.6), (0.14, -0.42),
                                      (0.24, -0.3)],
                                     [(0.0, -0.56), (-0.08, -0.34), (-0.02, -0.18), (-0.08, -0.04)],
                                     [(0.1, -0.46), (0.2, -0.54), (0.32, -0.5)],
                                     [(-0.24, -0.44), (-0.3, -0.26), (-0.2, -0.14)]],
                              extra_ops=[crack_op(k, -0.4, -0.2, 0.16, branch=False)]))
    add(out, "landmark_runestone_mossy", B, "spire", "mossy carved runestone", ["landmark", "runestone"], 46, 78, 3,
        lambda r, k: rec_runestone(r, k, glyphs=("algiz", "kenaz", "tiwaz"), glow="host",
                                   cap_main=moss_cap(k, 0.18, 3)))
    add(out, "landmark_traveler_cairn", B, "spire", "traveler's stacked cairn", ["landmark", "cairn"], 44, 68, 3,
        lambda r, k: rec_cairn(r, k, cap_main=moss_cap(k, 0.2, 1)))
    add(out, "landmark_stone_arch", B, "giant", "ancient mossy stone arch", ["landmark", "arch"], 108, 94, 5,
        lambda r, k: rec_arch(r, k, style="landmark", cap_main=moss_cap(k, 0.14, 3), patches=True, vines=3, ramp_legs=("base", "alt")))
    add(out, "landmark_meteor_crater", B, "giant", "scorched meteor impact crater", ["landmark", "crater"], 114, 86, 5,
        lambda r, k: rec_crater(r, k))



# ===========================================================================
# R2 smooth / eroded boulder family: 50 IDs (5 per biome x 9 + 5 Coastal)
# ===========================================================================
def smooth_rocks(out: list) -> None:
    """Soft, water-worn, banded-cel-shaded boulders alongside the faceted crags."""
    # ---- EmeraldMeadow ----
    B = "EmeraldMeadow"
    add(out, "rock_meadow_pebble_smooth", B, "pebble", "water-worn meadow pebbles", ["pebble", "smooth", "round"], 28, 22, 2,
        lambda r, k: rec_smooth_pebbles(r, k))
    add(out, "rock_meadow_small_smooth", B, "small", "smooth meadow cobble", ["small", "smooth", "round"], 36, 30, 3,
        lambda r, k: rec_smooth_small(r, k, style="round", patch=True))
    add(out, "rock_meadow_boulder_smooth", B, "boulder", "soft eroded meadow boulder", ["boulder", "smooth", "eroded"], 52, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="smooth", style="dome",
                                        cap_main=moss_cap(k, 0.15, 2), comp_cap=moss_cap(k, 0.2, 1), patch=True))
    add(out, "rock_meadow_boulder_eroded", B, "boulder", "grooved meadow boulder", ["boulder", "smooth", "eroded"], 54, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="eroded", style="egg",
                                        cap_main=moss_cap(k, 0.13, 2), patch=True))
    add(out, "rock_meadow_giant_whaleback", B, "giant", "mossy whaleback dome", ["giant", "smooth", "whaleback"], 114, 86, 5,
        lambda r, k: rec_smooth_whaleback(r, k, cap_main=moss_cap(k, 0.12, 3), comp_cap=moss_cap(k, 0.16, 2), patch=True))

    # ---- AutumnWoodland ----
    B = "AutumnWoodland"
    add(out, "rock_autumn_pebble_smooth", B, "pebble", "river pebbles with fallen leaves", ["pebble", "smooth", "round"], 28, 22, 2,
        lambda r, k: rec_smooth_pebbles(r, k,
                                        extra_ops=[leaves_op(k, 0.0, -0.16, 0.3, 0.16, count=3, only_top=False)]))
    add(out, "rock_autumn_small_smooth", B, "small", "smooth woodland cobble", ["small", "smooth", "round"], 36, 30, 3,
        lambda r, k: rec_smooth_small(r, k, style="egg", patch=True,
                                      extra_ops=[leaves_op(k, 0.02, -0.78, 0.22, 0.1, count=3)]))
    add(out, "rock_autumn_boulder_smooth", B, "boulder", "leaf-capped smooth boulder", ["boulder", "smooth", "leaves"], 52, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="smooth", style="dome",
                                        cap_main=cap("leaf_orange", 0.16, 2), comp_cap=cap("leaf_gold", 0.2, 1),
                                        leaves=True, patch=True))
    add(out, "rock_autumn_boulder_eroded", B, "boulder", "weathered autumn twosome", ["boulder", "smooth", "eroded"], 54, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="eroded", style="egg",
                                        cap_main=cap("leaf_gold", 0.13, 2), leaves=True, patch=True))
    add(out, "rock_autumn_giant_whaleback", B, "giant", "leaf-strewn whaleback dome", ["giant", "smooth", "whaleback"], 114, 86, 5,
        lambda r, k: rec_smooth_whaleback(r, k, cap_main=cap("leaf_orange", 0.12, 3), comp_cap=cap("leaf_gold", 0.16, 2),
                                          leaves=True, patch=True))

    # ---- BorealTaiga ----
    B = "BorealTaiga"
    add(out, "rock_taiga_pebble_smooth", B, "pebble", "glacial river pebbles", ["pebble", "smooth", "round"], 28, 22, 2,
        lambda r, k: rec_smooth_pebbles(r, k))
    add(out, "rock_taiga_small_smooth", B, "small", "smooth taiga cobble", ["small", "smooth", "round"], 36, 30, 3,
        lambda r, k: rec_smooth_small(r, k, style="round", patch=True))
    add(out, "rock_taiga_boulder_smooth", B, "boulder", "lichen-dotted smooth boulder", ["boulder", "smooth", "eroded"], 52, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="smooth", style="egg",
                                        cap_main=moss_cap(k, 0.14, 2), comp_cap=moss_cap(k, 0.2, 1), patch=True))
    add(out, "rock_taiga_boulder_eroded", B, "boulder", "rain-scoured taiga boulder", ["boulder", "smooth", "eroded"], 54, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="eroded", style="round",
                                        cap_main=moss_cap(k, 0.12, 2), patch=True))
    add(out, "rock_taiga_giant_whaleback", B, "giant", "moss-backed whaleback dome", ["giant", "smooth", "whaleback"], 114, 86, 5,
        lambda r, k: rec_smooth_whaleback(r, k, cap_main=moss_cap(k, 0.11, 3), comp_cap=moss_cap(k, 0.16, 2), patch=True))

    # ---- SnowyAlpine ----
    B = "SnowyAlpine"
    add(out, "rock_alpine_pebble_smooth", B, "pebble", "snow-dusted river pebbles", ["pebble", "smooth", "snow"], 28, 22, 2,
        lambda r, k: rec_smooth_pebbles(r, k,
                                        extra_ops=[dust_op(k, 0.0, -0.24, 0.34, 0.14, count=4, cap_name="snow")]))
    add(out, "rock_alpine_small_smooth", B, "small", "frost-worn smooth cobble", ["small", "smooth", "round"], 36, 30, 3,
        lambda r, k: rec_smooth_small(r, k, style="dome", cap_main=snow_cap(0.2, 2), patch=True))
    add(out, "rock_alpine_boulder_smooth", B, "boulder", "snow-capped smooth boulder", ["boulder", "smooth", "snow"], 52, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="smooth", style="dome",
                                        cap_main=snow_cap(0.16, 3), comp_cap=snow_cap(0.22, 2), patch=True))
    add(out, "rock_alpine_boulder_eroded", B, "boulder", "glacially eroded twosome", ["boulder", "smooth", "eroded"], 54, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="eroded", style="round",
                                        cap_main=snow_cap(0.14, 2), comp_cap=snow_cap(0.2, 2), patch=True))
    add(out, "rock_alpine_giant_whaleback", B, "giant", "snow-laden whaleback dome", ["giant", "smooth", "whaleback"], 114, 86, 5,
        lambda r, k: rec_smooth_whaleback(r, k, cap_main=snow_cap(0.14, 4), comp_cap=snow_cap(0.2, 2), patch=True))

    # ---- GloamfenMarsh ----
    B = "GloamfenMarsh"
    add(out, "rock_marsh_pebble_smooth", B, "pebble", "wet bog pebbles", ["pebble", "smooth", "round"], 28, 22, 2,
        lambda r, k: rec_smooth_pebbles(r, k))
    add(out, "rock_marsh_small_smooth", B, "small", "smooth bog cobble", ["small", "smooth", "round"], 36, 30, 3,
        lambda r, k: rec_smooth_small(r, k, style="round", cap_main=moss_cap(k, 0.2, 2), patch=True))
    add(out, "rock_marsh_boulder_smooth", B, "boulder", "moss-draped smooth boulder", ["boulder", "smooth", "eroded"], 52, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="smooth", style="round",
                                        cap_main=moss_cap(k, 0.17, 3), comp_cap=moss_cap(k, 0.22, 2), patch=True))
    add(out, "rock_marsh_boulder_eroded", B, "boulder", "water-worn marsh twosome", ["boulder", "smooth", "eroded"], 54, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="eroded", style="egg",
                                        cap_main=moss_cap(k, 0.14, 3), patch=True))
    add(out, "rock_marsh_giant_whaleback", B, "giant", "moss-blanketed whaleback", ["giant", "smooth", "whaleback"], 114, 86, 5,
        lambda r, k: rec_smooth_whaleback(r, k, cap_main=moss_cap(k, 0.13, 4), comp_cap=moss_cap(k, 0.18, 2), patch=True))

    # ---- SunlitSavanna ----
    B = "SunlitSavanna"
    add(out, "rock_savanna_pebble_smooth", B, "pebble", "sun-warmed river pebbles", ["pebble", "smooth", "round"], 28, 22, 2,
        lambda r, k: rec_smooth_pebbles(r, k,
                                        extra_ops=[dust_op(k, 0.0, -0.24, 0.3, 0.14, count=3, cap_name="sand")]))
    add(out, "rock_savanna_small_smooth", B, "small", "sun-bleached smooth cobble", ["small", "smooth", "round"], 36, 30, 3,
        lambda r, k: rec_smooth_small(r, k, style="egg", patch=True,
                                      extra_ops=[grass_op(k, 0.34, 0.0, 4, 0.24, 2, 0.6)]))
    add(out, "rock_savanna_boulder_smooth", B, "boulder", "sand-polished smooth boulder", ["boulder", "smooth", "eroded"], 52, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="smooth", style="dome", cap_main=moss_cap(k, 0.1, 1),
                                        dust=True, patch=True))
    add(out, "rock_savanna_boulder_eroded", B, "boulder", "wind-carved savanna twosome", ["boulder", "smooth", "eroded"], 54, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="eroded", style="round",
                                        cap_main=moss_cap(k, 0.1, 1), dust=True, patch=False))
    add(out, "rock_savanna_giant_whaleback", B, "giant", "sun-baked whaleback dome", ["giant", "smooth", "whaleback"], 114, 86, 5,
        lambda r, k: rec_smooth_whaleback(r, k, cap_main=moss_cap(k, 0.09, 2), dust=True, patch=True,
                                          extra_ops=[grass_op(k, 0.4, 0.0, 5, 0.1, 3, 0.7)]))

    # ---- SunbakedDesert ----
    B = "SunbakedDesert"
    add(out, "rock_desert_pebble_smooth", B, "pebble", "sand-polished desert pebbles", ["pebble", "smooth", "round"], 28, 22, 2,
        lambda r, k: rec_smooth_pebbles(r, k,
                                        extra_ops=[dust_op(k, 0.0, -0.24, 0.3, 0.14, count=3, cap_name="sand")]))
    add(out, "rock_desert_small_smooth", B, "small", "ventifact smooth cobble", ["small", "smooth", "round"], 36, 30, 3,
        lambda r, k: rec_smooth_small(r, k, style="egg",
                                      extra_ops=[dust_op(k, 0.0, -0.72, 0.26, 0.1, count=4, cap_name="sand")]))
    add(out, "rock_desert_boulder_smooth", B, "boulder", "sand-blasted smooth boulder", ["boulder", "smooth", "eroded"], 52, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="smooth", style="dome", dust=True, patch=False))
    add(out, "rock_desert_boulder_eroded", B, "boulder", "wind-sculpted desert twosome", ["boulder", "smooth", "eroded"], 54, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="eroded", style="egg",
                                        dust=True, patch=False))
    add(out, "rock_desert_giant_whaleback", B, "giant", "eroded sandstone whaleback", ["giant", "smooth", "whaleback"], 114, 86, 5,
        lambda r, k: rec_smooth_whaleback(r, k, dust=True, patch=False))

    # ---- Rainforest ----
    B = "Rainforest"
    add(out, "rock_rainforest_pebble_smooth", B, "pebble", "jungle stream pebbles", ["pebble", "smooth", "round"], 28, 22, 2,
        lambda r, k: rec_smooth_pebbles(r, k))
    add(out, "rock_rainforest_small_smooth", B, "small", "mossy smooth cobble", ["small", "smooth", "round"], 36, 30, 3,
        lambda r, k: rec_smooth_small(r, k, style="round", cap_main=moss_cap(k, 0.2, 2), patch=True))
    add(out, "rock_rainforest_boulder_smooth", B, "boulder", "lush smooth boulder", ["boulder", "smooth", "eroded"], 52, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="smooth", style="dome",
                                        cap_main=moss_cap(k, 0.17, 3), comp_cap=moss_cap(k, 0.22, 2), patch=True))
    add(out, "rock_rainforest_boulder_eroded", B, "boulder", "mossy eroded twosome", ["boulder", "smooth", "eroded"], 54, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="eroded", style="egg",
                                        cap_main=moss_cap(k, 0.14, 3), patch=True))
    add(out, "rock_rainforest_giant_whaleback", B, "giant", "vine-draped whaleback dome", ["giant", "smooth", "whaleback"], 114, 86, 5,
        lambda r, k: rec_smooth_whaleback(r, k, cap_main=moss_cap(k, 0.12, 4), comp_cap=moss_cap(k, 0.17, 2),
                                          patch=True, vines=3))

    # ---- HighlandRock ----
    B = "HighlandRock"
    add(out, "rock_highland_pebble_smooth", B, "pebble", "highland river pebbles", ["pebble", "smooth", "round"], 28, 22, 2,
        lambda r, k: rec_smooth_pebbles(r, k))
    add(out, "rock_highland_small_smooth", B, "small", "lichen-flecked smooth cobble", ["small", "smooth", "round"], 36, 30, 3,
        lambda r, k: rec_smooth_small(r, k, style="round", patch=True))
    add(out, "rock_highland_boulder_smooth", B, "boulder", "lichen-spotted smooth boulder", ["boulder", "smooth", "eroded"], 52, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="smooth", style="dome",
                                        cap_main=moss_cap(k, 0.13, 2), comp_cap=moss_cap(k, 0.18, 1), patch=True))
    add(out, "rock_highland_boulder_eroded", B, "boulder", "granite whaleback twosome", ["boulder", "smooth", "eroded"], 54, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="eroded", style="slab",
                                        cap_main=moss_cap(k, 0.11, 2), patch=True))
    add(out, "rock_highland_giant_whaleback", B, "giant", "highland whaleback dome", ["giant", "smooth", "whaleback"], 114, 86, 5,
        lambda r, k: rec_smooth_whaleback(r, k, cap_main=moss_cap(k, 0.1, 3), comp_cap=moss_cap(k, 0.16, 2), patch=True))

    # ---- Coastal ----
    B = "Coastal"
    add(out, "rock_coastal_pebble_smooth", B, "pebble", "wave-tumbled beach pebbles", ["pebble", "smooth", "round"], 28, 22, 2,
        lambda r, k: rec_smooth_pebbles(r, k))
    add(out, "rock_coastal_small_smooth", B, "small", "wave-worn smooth cobble", ["small", "smooth", "round"], 36, 30, 3,
        lambda r, k: rec_smooth_small(r, k, style="round", patch=True,
                                      extra_ops=[barn_op(k, 0.0, -0.24, 0.3, 0.14, count=5),
                                                 dust_op(k, 0.0, -0.7, 0.24, 0.1, count=3, cap_name="sand")]))
    add(out, "rock_coastal_boulder_smooth", B, "boulder", "wave-worn smooth boulder", ["boulder", "smooth", "eroded"], 52, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="smooth", style="round",
                                        cap_main=moss_cap(k, 0.14, 2), comp_cap=moss_cap(k, 0.18, 1),
                                        patch=True, dust=True))
    add(out, "rock_coastal_boulder_tideworn", B, "boulder", "barnacled tide-worn twosome", ["boulder", "smooth", "eroded"], 54, 46, 4,
        lambda r, k: rec_smooth_boulder(r, k, variant="eroded", style="round",
                                        cap_main=moss_cap(k, 0.12, 2), dust=True, patch=False,
                                        extra_ops=[barn_op(k, -0.12, -0.18, 0.34, 0.14, count=9),
                                                   barn_op(k, 0.26, -0.12, 0.2, 0.12, count=5),
                                                   kelp_op(k, -0.34, -0.6, 0.36),
                                                   dust_op(k, -0.08, -0.82, 0.24, 0.1, count=4, cap_name="sand")]))
    add(out, "rock_coastal_giant_whaleback", B, "giant", "sea-worn whaleback islet", ["giant", "smooth", "whaleback"], 114, 86, 5,
        lambda r, k: rec_smooth_whaleback(r, k, cap_main=moss_cap(k, 0.12, 3), comp_cap=moss_cap(k, 0.16, 2),
                                          patch=True, dust=True, barnacles=True, kelp=True))


# ===========================================================================
# full roster
# ===========================================================================
def build_entries() -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []
    biome_meadow(out)
    biome_autumn(out)
    biome_taiga(out)
    biome_alpine(out)
    biome_marsh(out)
    biome_savanna(out)
    biome_desert(out)
    biome_rainforest(out)
    biome_highland(out)
    coastal(out)
    special(out)
    smooth_rocks(out)
    # sanity: ID uniqueness
    ids = [e["id"] for e in out]
    assert len(ids) == len(set(ids)), "duplicate entry IDs"
    # deterministic per-entry seed (own RNG stream)
    for e in out:
        e["seed"] = (stable_seed(e["id"]) ^ 0x9E3779B9) & 0x7FFFFFFF
    return out


if __name__ == "__main__":
    entries = build_entries()
    from collections import Counter
    print(len(entries), "entries")
    print(Counter(e["biome"] for e in entries))
    print(Counter(e["size_class"] for e in entries))
