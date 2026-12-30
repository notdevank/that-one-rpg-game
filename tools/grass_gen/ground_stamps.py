"""Curated G1 ground grass marks.

Each string is one pixel row, top → bottom. Columns are pixels left → right.
Anchors are bottom-centre; every stamp is placed wholly inside its own world cell
(no neighbour cells are inspected at runtime).

Gylph legend (resolved against the local ground tone and biome accents in
crates/terrain_smooth/src/grass_paint.rs):

    .  transparent (ground shows)
    d  deep      tone - 2
    s  shadow    tone - 1
    b  body      tone
    l  light     tone + 1
    h  hi        tone + 2
    H  sunlit    tone + 3 (clipped; also a touch of the top-end highlight)
    k  ink/seam  darkened deep tone
    a  accent A  biome detail_a (yellow / amber / sun)
    c  accent B  biome detail_b (poppy / coral / orchid)
    w  petal     warm white

Design rules:
  * a mark reads as a fan of 2-3 pointed blades from a dark root (d/s), never a
    blob and never a single floating pixel
  * lit columns/peaks sit on the left/top; shade sits on the right/bottom
  * no mark exceeds 6 px wide (small), 13 px wide (medium), 6 px (leaf) or 5 px
    (flower) so the whole stamp fits its own jittered cell
"""

from __future__ import annotations

# --- tiny blade ticks, 10 px cell --------------------------------------------
TICKS: list[list[str]] = [
    [".h.", ".l.", ".s."],
    [".lh.", "..l.", "..s."],
    ["l..h", ".l.l", "..s."],
    ["..h..", ".l.l.", "..s.."],
    [".l.h", ".ss."],
    ["lh.", ".s."],
]

# --- small fans, 16 px cell --------------------------------------------------
SMALL: list[list[str]] = [
    [".h..h.", ".l..l.", ".lh.l.", ".sbbs.", "..dd.."],
    [".l...h", ".l..hl", ".sl.l.", "..dds."],
    [".h..h.", "..l.l.", ".lsl.b", "..dd.."],
    [".h...h", ".l.h.l", ".lll.l", "..sbs.", "...d.."],
    ["..h..", ".hlh.", ".sbs.", "..d.."],
    [".l.h.", ".lhl.", "..bs.", "..d.."],
    ["..h...h", "..l..hl", ".h.l.l.", ".l.ll.b", "..sbbs."],
    [".h.h.", "l.l.l", ".lbl.", "..d.."],
]

# --- medium clumps, 40 px cell -----------------------------------------------
MEDIUM: list[list[str]] = [
    [
        "...h....h..",
        "...l....l..",
        ".h.l..h.l.h",
        ".l.ll.l.l.l",
        ".l.sb.b.bb.",
        "..sbbbbbs..",
        "...dssdd...",
    ],
    [
        "....h...h...",
        "....l...l...",
        ".h..l..hl..h",
        ".l.hl..ll.h.",
        ".ll.ll.hl.l.",
        ".sb.sb.bb.b.",
        "..sbbbbbbs..",
        "...ds.dd....",
    ],
    [
        "..h...h...h..",
        ".h.l.h.l.h.l.",
        ".l.lll.lll.l.",
        ".sb.bbsbb.bs.",
        "..sbbbbbbbs..",
        "...dsdsdsd...",
    ],
    [
        "....h.h...",
        "....l.l...",
        "...hl.lh..",
        "..h.l.l.h.",
        "..l.lll.l.",
        "..l.sb.b..",
        "...sbbbs..",
        "....ddd...",
    ],
    [
        ".h....h...h.",
        ".l.h..l..hl.",
        ".l.l.hl.ll..",
        ".sbbbsb.bb..",
        "..sbbsbbbs..",
        "...dsddsd...",
    ],
    [
        "..h.h.h..",
        ".l.lbl.l.",
        ".sbbbbbs.",
        "..sbbsbs.",
        "...dsd...",
    ],
    [
        "....h.....h....",
        "....l....hl....",
        ".h..l...hl.l.h.",
        ".l.hl...ll.l.l.",
        ".ll.ll.hll.ll..",
        ".sb.sb.bb.bb.b.",
        "..sbbbbbbbbbs..",
        "...dsdssdsd....",
    ],
    [
        ".h...h...h..",
        ".l.h.l..hl..",
        ".l.l.l.hl.l.",
        ".ll.ll.ll.l.",
        ".sb.bbsbb.b.",
        "..sbbbbbs...",
        "...dsdsd....",
    ],
]

# --- hero clumps, 72 px cell -------------------------------------------------
HERO: list[list[str]] = [
    [
        ".....h....h....h.....",
        ".....l...hl....l.....",
        "..h..l...hl..h.l..h..",
        "..l.hl..hhll.hl...l..",
        "..l.ll..llll.ll.h.l..",
        "..l.ll.hl.bl.ll.lll..",
        "..s.bs.bb.bs.bb.bb.b.",
        "...sbbbbbbbbbbsbbbs..",
        "....dsdssbbssdsdsd...",
        "......d.......d......",
    ],
    [
        "....h.....h.....h....",
        "....l....hl.....l....",
        "..h.l...hl.l..h.l.h..",
        ".h.ll..hll.ll.l.ll...",
        ".l.ll..lll.ll.l.ll.h.",
        ".l.ll.hl.bl.ll.ll.l..",
        ".s.bs.bb.bs.bs.bsb...",
        "..sbbbbbbbbbbbbbbbs..",
        "...dsdssdsdsdssdsd...",
        ".....d.........d.....",
    ],
    [
        "...h...h...h...h...h..",
        "...l..hl...l..hl...l..",
        ".h.l..ll.h.l..ll.h.l..",
        ".l.ll.ll.l.ll.ll.l.ll.",
        ".l.ll.ll.l.ll.ll.l.ll.",
        ".sbbsbbsbsbbsbbsbsbb..",
        "..sbbbbbbbbbbbbbbbs...",
        "...dsdsdsdsdsdsdsd....",
    ],
    [
        ".h....h....h....h....",
        ".l...hl....l...hl....",
        ".l..hll.h..l..hll.h..",
        ".ll.lll.l.ll.lll.l...",
        ".sb.bb.b.bsb.bb.b.h..",
        "..sbbbbbsbbbsbbbs....",
        "...dsdsddsdsdsdd.....",
        ".....................",
    ],
]

# --- tiny flower marks, 48 px cell -------------------------------------------
FLOWERS: list[list[str]] = [
    [".w.w.", "wawaw", ".www.", "..s.."],
    [".a.a.", ".aaa.", "..s.."],
    ["w.a.w", "aawa.", ".www.", "..s.."],
    [".c.c", "cac.", ".cc.", "..s."],
]

# --- fallen-leaf marks for autumn turf, 24 px cell ----------------------------
LEAVES: list[list[str]] = [
    [".aa..", "aHaa.", ".sa.."],
    [".cc..", "cHcc.", ".sc.."],
    [".aa.", "aHaa", ".sa."],
    ["a.a...", "aHacc.", ".sa.c."],
]

# glyph -> tone/role code consumed by grass_paint.rs
GLYPH_CODES: dict[str, int] = {
    "d": 1,   # 1..6 = tone offset (code - 3)
    "s": 2,
    "b": 3,
    "l": 4,
    "h": 5,
    "H": 6,
    "a": 8,   # detail_a
    "c": 9,   # detail_b
    "w": 10,  # warm white petal
    "k": 11,  # ink/seam
}

SETS: dict[str, tuple[int, int, int, int, int, list[list[str]]]] = {
    # name: (cell, anchor_x_lo, anchor_x_span, anchor_y_lo, anchor_y_span, stamps)
    "LEAVES": (24, 4, 16, 10, 11, LEAVES),
    "TICKS": (8, 2, 4, 3, 4, TICKS),
    "SMALL": (14, 3, 8, 5, 8, SMALL),
    "MEDIUM": (30, 8, 15, 10, 14, MEDIUM),
    "HERO": (56, 12, 32, 18, 28, HERO),
    "FLOWERS": (48, 10, 28, 14, 26, FLOWERS),
}


def validate() -> list[str]:
    errors: list[str] = []
    for name, (cell, ax0, axs, ay0, ays, stamps) in SETS.items():
        for i, rows in enumerate(stamps):
            w = len(rows[0])
            if any(len(r) != w for r in rows):
                errors.append(f"{name}[{i}]: ragged rows {[len(r) for r in rows]}")
                continue
            h = len(rows)
            if w > cell or h > cell:
                errors.append(f"{name}[{i}]: larger than cell")
            for ch in "".join(rows):
                if ch != "." and ch not in GLYPH_CODES:
                    errors.append(f"{name}[{i}]: unknown glyph {ch!r}")
            # worst-case anchor positions keep the stamp inside its cell
            for ax in (ax0, ax0 + axs - 1):
                for ay in (ay0, ay0 + ays - 1):
                    x0 = ax - w // 2
                    x1 = x0 + w - 1
                    y0 = ay - h + 1
                    if x0 < 0 or x1 >= cell or y0 < 0 or ay >= cell:
                        errors.append(f"{name}[{i}]: anchor ({ax},{ay}) escapes cell at x {x0}..{x1}, y {y0}..{ay}")
    return errors


def packed_pixels(rows: list[str]) -> list[tuple[int, int, int]]:
    out: list[tuple[int, int, int]] = []
    for y, row in enumerate(rows):
        for x, ch in enumerate(row):
            if ch != ".":
                out.append((x, y, GLYPH_CODES[ch]))
    return out
