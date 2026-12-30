#!/usr/bin/env python3
"""Prototype: hand-posed 20x32 jump frames for the S-facing hero."""
from PIL import Image, ImageDraw
import numpy as np

W, H = 20, 32
C = {
    '#': (58, 34, 24), 'D': (118, 60, 40), 's': (165, 99, 65), 'm': (190, 124, 79),
    'b': (220, 160, 100), 'H': (252, 204, 150), 'L': (28, 38, 60), 'E': (33, 129, 178),
    'G': (206, 238, 253), '.': (0, 0, 0, 0),
}


def empty():
    return np.zeros((H, W, 4), dtype=np.uint8)


def put(a, x, y, col):
    if 0 <= x < W and 0 <= y < H:
        a[y, x, :3] = C[col]
        a[y, x, 3] = 255


def clear(a, x, y):
    if 0 <= x < W and 0 <= y < H:
        a[y, x] = (0, 0, 0, 0)


def stamp_rect(dst, src, x0, y0, x1, y1, dx, dy):
    for y in range(y0, y1):
        for x in range(x0, x1):
            px = src[y, x]
            if px[3]:
                nx, ny = x + dx, y + dy
                if 0 <= nx < W and 0 <= ny < H:
                    dst[ny, nx] = px


def line_mask(path, width=2):
    """Fill mask of a 2px-wide limb along pixel-anchor points (top-left of the fill block)."""
    m = np.zeros((H, W), dtype=bool)
    for (x0, y0), (x1, y1) in zip(path, path[1:]):
        steps = max(abs(x1 - x0), abs(y1 - y0), 1)
        for i in range(steps + 1):
            t = i / steps
            cx = int(round(x0 + (x1 - x0) * t))
            cy = int(round(y0 + (y1 - y0) * t))
            for yy in range(cy, cy + width):
                for xx in range(cx, cx + width):
                    if 0 <= xx < W and 0 <= yy < H:
                        m[yy, xx] = True
    return m


def draw_limb(dst, path, fill='b', shade='s', outline='#', width=2):
    fm = line_mask(path, width)
    # outline = 8-neighbour dilation minus fill
    om = np.zeros_like(fm)
    ys, xs = np.where(fm)
    for y, x in zip(ys, xs):
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                ny, nx = y + dy, x + dx
                if 0 <= ny < H and 0 <= nx < W and not fm[ny, nx]:
                    om[ny, nx] = True
    # paint outline first
    for y, x in zip(*np.where(om)):
        dst[y, x, :3] = C[outline]
        dst[y, x, 3] = 255
    # fill: bottom edge shaded
    for y, x in zip(ys, xs):
        col = shade if (y + 1 >= H or not fm[y + 1, x]) else fill
        dst[y, x, :3] = C[col]
        dst[y, x, 3] = 255


TORSO_ROWS = {
    13: '......#bs##sb#......',
    14: '.....#bbbssbbb#.....',
    15: '.....#bbbbbbbb#.....',
    16: '.....#bbbbbbbb#.....',
    17: '......#sbDDbs#......',
    18: '......#sbbbbs#......',
    19: '......#bbbbbb#......',
    20: '......#sbbbbs#......',
    21: '......#bbbbbb#......',
    22: '......#bbDDbb#......',
}


def body_S(dst, idle, dy=0, dx=0):
    # head + neck rows 4..12 from the locked idle frame
    stamp_rect(dst, idle, 0, 4, W, 13, dx, dy)
    # shoulder yoke rows 13..16 from idle
    stamp_rect(dst, idle, 0, 13, W, 17, dx, dy)
    # clean armless torso core rows 17..22
    for y in range(17, 23):
        row = TORSO_ROWS[y]
        for x, ch in enumerate(row):
            if ch != '.':
                put(dst, x + dx, y + dy, ch)


def make_S(dy, arms, legs, dx=0, land_idle=None):
    """arms/legs paths are in neutral-torso coordinates; dy is added."""
    a = empty()
    for path in legs:
        p2 = [(x, y + dy) for x, y in path]
        draw_limb(a, p2, fill='b', shade='s')
    for path in arms:
        p2 = [(x, y + dy) for x, y in path]
        draw_limb(a, p2, fill='b', shade='s', width=1)
    body_S(a, idle, dy=dy, dx=dx)
    return a


if __name__ == '__main__':
    R = 'pixel_chars/hero/refined/'
    idle = np.array(Image.open(R + 'hero_idle_S_native.png').convert('RGBA'))[:, :20]

    A_CROUCH = [[(4, 14), (3, 18), (3, 21)], [(14, 14), (15, 18), (15, 21)]]
    A_LAUNCH = [[(4, 14), (3, 11), (4, 8)], [(14, 14), (15, 11), (14, 8)]]
    A_RISE = [[(4, 14), (2, 10), (2, 6)], [(14, 14), (16, 10), (16, 6)]]
    A_APEX = [[(4, 14), (2, 10), (2, 5)], [(14, 14), (16, 10), (16, 5)]]
    A_FALL = [[(4, 14), (2, 12), (2, 8)], [(14, 14), (16, 12), (16, 8)]]
    A_LAND = [[(4, 14), (2, 17), (2, 20)], [(14, 14), (16, 17), (16, 20)]]

    L_STAND = [[(7, 22), (7, 26), (7, 30)], [(11, 22), (11, 26), (11, 30)]]
    L_CROUCH = [[(7, 22), (5, 25), (6, 27)], [(11, 22), (13, 25), (12, 27)]]
    L_LAUNCH = [[(7, 22), (7, 25), (7, 29)], [(11, 22), (11, 25), (11, 29)]]
    L_RISE = [[(7, 22), (5, 24), (5, 27)], [(11, 22), (13, 24), (13, 27)]]
    L_APEX = [[(7, 22), (5, 24), (5, 26), (7, 27)], [(11, 22), (13, 24), (13, 26), (11, 27)]]
    L_APEX2 = [[(7, 22), (4, 24), (4, 27), (6, 28)], [(11, 22), (14, 24), (14, 27), (12, 28)]]
    L_FALL = [[(7, 22), (6, 25), (5, 28)], [(11, 22), (12, 25), (13, 28)]]
    L_LAND = [[(7, 22), (5, 25), (6, 27)], [(11, 22), (13, 25), (12, 27)]]

    frames = []
    frames.append(make_S(2, A_CROUCH, L_CROUCH))
    frames.append(make_S(0, A_LAUNCH, L_LAUNCH))
    frames.append(make_S(-2, A_RISE, L_RISE))
    frames.append(make_S(-3, A_APEX, L_APEX))
    frames.append(make_S(-2, A_FALL, L_FALL))
    frames.append(make_S(-1, A_FALL, L_FALL))
    frames.append(make_S(2, A_LAND, L_LAND))
    frames.append(idle.copy())

    bg = (40, 58, 48, 255); S = 8; pad = 14; top = 26; cw, ch = 20 * S, 32 * S
    cv = Image.new('RGBA', (4 * cw + 5 * pad, top + 2 * ch + 3 * pad), bg)
    dr = ImageDraw.Draw(cv)
    labels = ['F1 crouch', 'F2 launch', 'F3 rise', 'F4 apex', 'F5 fall1', 'F6 fall2', 'F7 land', 'F8 recover']
    for i, a in enumerate(frames):
        x = pad + (i % 4) * (cw + pad); y = top + (i // 4) * (ch + pad)
        cv.alpha_composite(Image.fromarray(a, 'RGBA').resize((cw, ch), Image.NEAREST), (x, y))
        dr.text((x + 2, y + 2), labels[i], fill=(240, 240, 230, 255))
    cv.convert('RGB').save('pixel_chars/hero/tmp/jump_rig_S_v1.png')
    strip = Image.new('RGBA', (160, 32), (0, 0, 0, 0))
    for i, a in enumerate(frames):
        strip.alpha_composite(Image.fromarray(a, 'RGBA'), (i * 20, 0))
    strip.save('pixel_chars/hero/tmp/jump_rig_S_v1_strip.png')
