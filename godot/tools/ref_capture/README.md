# Bevy reference captures (screenshots)

These are optional visual references taken from the unmodified Bevy binary
`target/release/pixel_water_sim` running on the live Wayland/niri session
(`WAYLAND_DISPLAY=wayland-1`, `DISPLAY=:0`, 1920×1080 eDP-1).

## Files

| File | What |
|---|---|
| `beach_reference_480x270.png` | The 480×270 game playfield cropped at 1:1 from the full-screen shot |
| `beach_reference_window.png` | The full niri tile containing the game window (960×1025 + titlebar) |
| `beach_fullscreen_1920x1080.png` | Raw full-screen `grim` capture, including other windows on the left half |

## How these were produced

```bash
cd "/home/devank/Projects/that one rpg game"
(timeout 30 ./target/release/pixel_water_sim > /tmp/bevy_run.log 2>&1 & echo $! > /tmp/bevy_pid)
sleep 14
grim /tmp/bevy_shot.png
kill $(cat /tmp/bevy_pid)
```

The game boots directly into **Sunlit Cove Beach** (default scene in the prebuilt binary).
niri places the new window in the focused column on the right half of the screen (tile
x=960..1920). The Bevy window renders the 480×270 canvas at **1×**, centered in the tile
(the HUD says `480x270 @ 1x`): its screen rectangle was measured as
**x=1200..1680, y=428..698** (a 480×270 crop), verified by the player sprite appearing at
logical `(216,82)` = `BEACH_PLAYER_START`.

## Important observation: the captured playfield is dark

Both attempts (8 s and 14 s after launch) produced a **uniform dark navy playfield**
(mean RGB ≈ `[12, 26, 38]`) with only the animated elements visible: the player sprite,
a few fish/critter sprites, foam/sparkle particles and a couple of brown rock/prop pixels.
The baked scene/terrain texture (`scene_tex`) does **not** appear in the live window here.
No shader/GPU errors were logged (Vulkan on NVIDIA RTX 2050, driver 620.85.02; log lines
only contain normal startup INFO messages), and the HUD reads `Time 12:13`, so this is
not an obvious night-tint effect.

So this capture is **not a good visual-parity target** for the full scene. The deterministic
data goldens under `godot/tests/golden/` (scene/meta/flow/world/sim RGBA + PNG previews)
are the authoritative Bevy reference for terrain, palette and sim state. The capture is
still useful for HUD text/bars layout, player scale/anchor and particle look.

The window is ephemeral: the game was killed right after the shot. Re-running while other
agents are using the display may focus-steal/tile differently; re-measure the crop origin
via niri `msg --json windows` if the layout changes.
