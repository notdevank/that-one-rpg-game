# Painterly Forest Style Brief (v3 direction, 2026-12-26)

Status: **target art direction for the RPG pillar.** Supersedes the flat three-tone terrain pass and
the "clean modern fantasy" object restyle wherever they conflict. Reference: user-supplied
SpriteCook "Traveling Waves" forest still (phone screenshot, used for look study only — nothing is
copied). Existing `docs/art-direction.md` remains valid for technical rules (16px grid, 3/4
projection, anchors, registry), palette/rendering rules below override its v2 look rules.

Update (2026-12-26, same day): the user added the **Pixel Crawler Free Pack** (Anokolisa) to
`assets/`, first scoped it to nature scatter props, then extended it to **terrain ground textures**
and settled the overall style on **Pixel Crawler style** — warm-umber 1px outlines, crisp faceted
planes (see `docs/art-direction.md`). This painterly brief is retained as development history; the
SpriteCook reference no longer governs the final look.

## What the reference is

A lush painterly pixel-art woodland seen 3/4 top-down: a sunlit clearing framed by dark canopy;
big broadleaf trees with layered, golden-lit crowns and deep teal shadows; tall conifers; mossy
boulders, ferns, grasses, small red/blue/yellow flowers; earth path through moss-and-olive ground
with pools of light.

## Light and palette

- Sun from the **top-left through canopy**: warm khaki / ochre / olive-gold on sunlit upper-left
  surfaces, deep teal/forest-green shadows, moss/olive mids, warm earth browns, sage-grey stone,
  tiny saturated flower accents (red, blue, yellow, white).
- Reference anchor swatches (sampled from the still):
  - highlights: `#c9bc98 #a79b69 #9b864a #8d8a47 #8a7440 #838442`
  - mids: `#787c3d #767b3a #677440 #626d3c #565f38`
  - shadows: `#2e4a40 #263f39 #122120 #0e1919 #041211`
  - earth: `#644f35 #4f402d #3f3528 #715a35`
  - stone: `#73776b #989a91`
- Per-biome translation keeps each biome's identity (palette + species) but the same lighting
  logic: shadow tones lean teal/blue-green, highlights stay warm.
- High value contrast: dark canopy frames bright clearings; brightest highlights are sparse and
  small.

## Rendering rules

- **Painterly pixel clusters, 5–6 tones per mass.** No hard navy outline: forms are separated by
  deep green/teal/brown contour tones and light-vs-dark planes.
- **Foliage:** overlapping leaf clumps of 2–5px dabs; each clump lit top-left (warm) with a deep
  teal underside, plus occasional bright leaf dapples. Silhouettes lumpy and organic — never
  perfect circles or rectangles.
- **Trunks:** textured bark planes (3–4 tones), root flare, moss at the base.
- **Ground:** mosaic of moss / earth / teal-shadow patches; dappled light pools with clustered,
  scalloped edges; leaf litter, grass clumps, tiny flowers, pebbles. Texture is *structured* —
  patch- and cluster-based, never uniform salt-and-pepper, never dither fills, never per-pixel
  random noise.
- **Cliffs / building walls:** mossy layered rock and weathered surfaces with dappled light,
  vine/root curtains, readable strata and big shapes; no 1px hairlines.
- **Depth:** dark shade pools under trees; bright dapples in open ground; large forms read first,
  leaf detail second.

## Scale and anchors (480×270 view, 16px grid, 3/4 top-down)

- Hero broadleaf trees ~80–140px tall, canopy 70–120px wide; conifers ~70–120px tall; undergrowth
  10–30px; mossy rocks 14–36px; explorer stays 20×28 for now (detail pass later); buildings
  ~88–96px wide.
- Anchors and footprints stay metadata as defined in `docs/art-direction.md`; overhang behind the
  base is free.
- Each sprite must read at 1× — silhouette + 2–3 features; painterly detail is layered inside that.

## Do not

- Flat 2–3 tone toy shapes; hard navy outlines everywhere; near-white surfaces; uniform 1px
  stipple; dither gradient fills; anti-aliasing.

## Workstreams

- **Terrain painter** — painterly mosaic ground, dappled light pools, leaf litter, mossy cliffs,
  mossy stairs; keep determinism, chunk seams, tests and timing.
- **Flora** — procedural scatter props redone in the style: oak, autumn oak, pine, snow pine,
  acacia, jungle tree, dead tree, cactus, rocks, bushes, flowers, tufts, reeds, glowcaps.
- **Objects** — authored family (wayhouse, waystone, chests, signpost, campfire, fence, well)
  redone painterly, with biome-derived neutral materials + verdigris/teal/glow accents; IDs, tags
  and footprints unchanged.
- **Study scene** — a 480×270 meadow clearing with hero tree(s), conifers, undergrowth, mossy
  rocks, small flowers, dappled ground, the explorer and the wayhouse — the proof that the world
  and objects read as one painting.

## Non-reference notes

The reference has no UI, characters or buildings; those compositions follow the same palette,
lighting and detail rules. All art stays original and code-authored in this repository.
