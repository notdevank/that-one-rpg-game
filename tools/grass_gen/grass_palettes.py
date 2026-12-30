"""Project-owned G1 grass palettes — hue-shifted 5-tone ramps for every biome.

Craft rules (studied from classic 16-bit RPG grass and the web references in
docs/grass-design.md, never sampled from another game):
  * every grass material is a SHORT ramp: deep / shadow / mid / light / hi
  * the hue turns from cool blue-green in the shaded base toward warm
    yellow-green (or straw gold) at the sunlit tips
  * mid tones carry the chroma; the darkest tones stay coloured, never black
  * one warm-umber ink (#281c0d) outlines every finished standing sprite
  * mean ramp saturation stays near 0.5 so grass sits inside the graded ground
    instead of popping neon

The ground-mark glyph codes (used by tools/grass_gen/grass_stamps.py) map onto
these ramps in crates/terrain_smooth/src/grass_paint.rs:

  d = deep      (tone - 2)
  s = shadow    (tone - 1)
  b = body      (tone)
  l = light     (tone + 1)
  h = hi        (tone + 2)
  H = sunlit    (lighten(ground[5], 0.16))
  k = ink/seam  (darken(ground[0], 0.28))
  a = accent_a  (biome detail_a — buttercup / amber / sun)
  c = accent_b  (biome detail_b — poppy / coral / orchid)
  w = petal     (warm white)
"""

from __future__ import annotations

from dataclasses import dataclass

RGB = tuple[int, int, int]

# One warm-umber ink for every outer silhouette (matches the project art contract).
INK: RGB = (40, 28, 13)
# Soft contact shadow colour + alpha steps (matches V5 flora / project contract).
SHADOW_RGB: RGB = (12, 18, 28)
SHADOW_ALPHAS: tuple[int, int, int] = (104, 68, 38)


@dataclass(frozen=True)
class GrassRamp:
    """Five flat tones, hue-shifted from a cool base to a warm tip."""
    deep: RGB
    shadow: RGB
    mid: RGB
    light: RGB
    hi: RGB

    @property
    def tones(self) -> tuple[RGB, RGB, RGB, RGB, RGB]:
        return (self.deep, self.shadow, self.mid, self.light, self.hi)


@dataclass(frozen=True)
class GrassPalette:
    name: str
    biome_key: str
    ramp: GrassRamp
    stem: RGB
    seed_shadow: RGB
    seed_mid: RGB
    seed_hi: RGB
    flower_petal: RGB      # primary tiny flower petal
    flower_center: RGB     # flower eye
    accent_petal: RGB      # secondary flower color (clover / alternate blooms)
    snow_tip: RGB | None = None


# ---------------------------------------------------------------------------
# Biome palettes
# ---------------------------------------------------------------------------
PALETTES: dict[str, GrassPalette] = {
    "meadow": GrassPalette(
        name="Emerald Meadow",
        biome_key="EmeraldMeadow",
        ramp=GrassRamp((30, 62, 44), (42, 90, 48), (66, 128, 48), (112, 166, 52), (174, 208, 86)),
        stem=(64, 110, 46),
        seed_shadow=(128, 90, 42), seed_mid=(190, 146, 68), seed_hi=(242, 214, 134),
        flower_petal=(250, 246, 232), flower_center=(250, 198, 72), accent_petal=(250, 222, 104),
    ),
    "autumn": GrassPalette(
        name="Autumn Woodland",
        biome_key="AutumnWoodland",
        ramp=GrassRamp((64, 42, 30), (98, 64, 34), (140, 98, 42), (184, 140, 56), (228, 190, 100)),
        stem=(110, 72, 38),
        seed_shadow=(112, 66, 34), seed_mid=(170, 112, 56), seed_hi=(234, 184, 112),
        flower_petal=(248, 240, 224), flower_center=(246, 182, 66), accent_petal=(236, 132, 96),
    ),
    "taiga": GrassPalette(
        name="Boreal Taiga",
        biome_key="BorealTaiga",
        ramp=GrassRamp((22, 48, 46), (32, 70, 62), (50, 98, 76), (84, 136, 92), (146, 184, 122)),
        stem=(44, 82, 68),
        seed_shadow=(92, 82, 58), seed_mid=(140, 126, 84), seed_hi=(204, 192, 138),
        flower_petal=(238, 242, 234), flower_center=(242, 208, 104), accent_petal=(142, 172, 232),
    ),
    "snowy": GrassPalette(
        name="Snowy Alpine",
        biome_key="SnowyAlpine",
        ramp=GrassRamp((56, 70, 82), (80, 96, 106), (108, 126, 124), (148, 166, 150), (208, 220, 212)),
        stem=(86, 100, 94),
        seed_shadow=(92, 86, 78), seed_mid=(140, 132, 118), seed_hi=(214, 210, 200),
        flower_petal=(250, 250, 248), flower_center=(246, 212, 112), accent_petal=(164, 190, 238),
        snow_tip=(238, 244, 252),
    ),
    "marsh": GrassPalette(
        name="Gloamfen Marsh",
        biome_key="GloamfenMarsh",
        ramp=GrassRamp((26, 46, 40), (38, 66, 48), (58, 92, 52), (96, 128, 64), (156, 182, 98)),
        stem=(50, 82, 52),
        seed_shadow=(82, 62, 36), seed_mid=(124, 98, 52), seed_hi=(184, 158, 92),
        flower_petal=(248, 244, 224), flower_center=(246, 214, 96), accent_petal=(170, 210, 214),
    ),
    "savanna": GrassPalette(
        name="Sunlit Savanna",
        biome_key="SunlitSavanna",
        ramp=GrassRamp((74, 52, 30), (112, 82, 34), (154, 118, 46), (198, 162, 66), (238, 212, 124)),
        stem=(122, 92, 40),
        seed_shadow=(118, 78, 38), seed_mid=(176, 128, 62), seed_hi=(240, 202, 126),
        flower_petal=(252, 246, 226), flower_center=(246, 176, 62), accent_petal=(238, 122, 74),
    ),
    "desert": GrassPalette(
        name="Sunbaked Desert",
        biome_key="SunbakedDesert",
        ramp=GrassRamp((64, 58, 38), (98, 90, 48), (136, 126, 60), (178, 166, 86), (226, 214, 138)),
        stem=(110, 98, 52),
        seed_shadow=(116, 82, 48), seed_mid=(168, 126, 76), seed_hi=(234, 200, 140),
        flower_petal=(250, 240, 222), flower_center=(246, 188, 82), accent_petal=(238, 152, 148),
    ),
    "rainforest": GrassPalette(
        name="Rainforest",
        biome_key="Rainforest",
        ramp=GrassRamp((16, 44, 34), (24, 72, 46), (38, 106, 58), (72, 148, 66), (138, 194, 92)),
        stem=(40, 88, 52),
        seed_shadow=(112, 70, 48), seed_mid=(176, 112, 72), seed_hi=(236, 182, 132),
        flower_petal=(250, 244, 238), flower_center=(250, 198, 84), accent_petal=(250, 138, 176),
    ),
    "highland": GrassPalette(
        name="Highland Rock",
        biome_key="HighlandRock",
        ramp=GrassRamp((46, 56, 48), (66, 82, 64), (92, 112, 82), (132, 150, 104), (186, 196, 142)),
        stem=(78, 92, 70),
        seed_shadow=(96, 86, 60), seed_mid=(146, 132, 92), seed_hi=(212, 198, 150),
        flower_petal=(248, 244, 228), flower_center=(242, 202, 98), accent_petal=(180, 166, 222),
    ),
    "coastal": GrassPalette(
        name="Coastal",
        biome_key="Coastal",
        ramp=GrassRamp((32, 62, 52), (46, 90, 66), (72, 124, 76), (116, 158, 88), (182, 202, 126)),
        stem=(64, 104, 70),
        seed_shadow=(122, 96, 58), seed_mid=(184, 150, 92), seed_hi=(242, 218, 154),
        flower_petal=(250, 248, 238), flower_center=(248, 208, 88), accent_petal=(246, 182, 110),
    ),
}

# Order used in the atlas and by the Rust loader (variant 0..5 per biome).
BIOME_ORDER: tuple[str, ...] = (
    "meadow", "autumn", "taiga", "snowy", "marsh",
    "savanna", "desert", "rainforest", "highland", "coastal",
)

# Variant order for PropKind::GrassTuft (variant_count = 6).
ARCHETYPES: tuple[str, ...] = ("short", "lush", "tall", "seed", "clover", "wide")


def rgb_hex(c: RGB) -> str:
    return "#%02x%02x%02x" % c


def hsv(c: RGB) -> tuple[float, float, float]:
    r, g, b = (v / 255.0 for v in c)
    mx, mn = max(r, g, b), min(r, g, b)
    d = mx - mn
    if d == 0:
        h = 0.0
    elif mx == r:
        h = (60 * ((g - b) / d)) % 360
    elif mx == g:
        h = 60 * ((b - r) / d) + 120
    else:
        h = 60 * ((r - g) / d) + 240
    return h, (0.0 if mx == 0 else d / mx), mx


def ramp_stats(ramp: GrassRamp) -> dict[str, float]:
    hs = [hsv(c) for c in ramp.tones]
    sats = [x[1] for x in hs]
    vals = [x[2] for x in hs]
    # signed hue turn from deep -> hi, wrapped to (-180, 180]
    shift = (hs[-1][0] - hs[0][0] + 180.0) % 360.0 - 180.0
    return {
        "mean_sat": sum(sats) / len(sats),
        "min_sat": min(sats),
        "max_sat": max(sats),
        "hue_shift": shift,
        "hue_shift_abs": abs(shift),
        "val_span": vals[-1] - vals[0],
    }


if __name__ == "__main__":
    for key in BIOME_ORDER:
        p = PALETTES[key]
        st = ramp_stats(p.ramp)
        print(
            f"{key:11s} meanSat={st['mean_sat']:.2f} hueShift={st['hue_shift']:+.0f} "
            f"valSpan={st['val_span']:.2f}  " + " ".join(rgb_hex(c) for c in p.ramp.tones)
        )
