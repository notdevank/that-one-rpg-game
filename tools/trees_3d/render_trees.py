#!/usr/bin/env python3
"""Blender entry: build, fit and render V7 3/4 top-down hero trees to passes (.npz).

  blender -b --factory-startup --python-exit-code 1 --python tools/trees_3d/render_trees.py -- \
      --out target/trees_v7/passes --ids all --spp 16 [--worker 0/4]

Each tree is built in 3D in code, its projected silhouette is fitted to the frozen V6
sprite height (uniform 3D scale, one render sample = one game pixel) and rendered with
the 3/4 top-down orthographic camera (front, 45 deg down).
"""
import argparse, json, os, sys, math, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
os.environ.setdefault('NB3_SCENE_SKILL', '/home/devank/.dsh/skills/nb3-pixel-scene-craft')
import bpy, numpy as np
import tree_kit as tk
import pvkit, pvparts as pp
from pvkit import MB, new_scene

DATA = json.load(open(os.path.join(HERE, 'tree_specs.json'), encoding='utf-8'))
SPECS = {s['id']: s for s in DATA['trees']}


def mesh_bounds_px():
    """projected art bounds of every mesh object: width, height in screen pixels."""
    xs, hs = [], []
    for o in bpy.data.objects:
        if o.type != 'MESH':
            continue
        mw = o.matrix_world
        n = len(o.data.vertices)
        if not n:
            continue
        co = np.empty(n * 3, dtype=np.float64)
        o.data.vertices.foreach_get('co', co)
        co = co.reshape(n, 3)
        m = np.array(mw)
        w = co @ m[:3, :3].T + m[:3, 3]
        xs.append(w[:, 0] * tk.PXM)
        hs.append(tk.ZPX * (w[:, 1] + w[:, 2]))
    x = np.concatenate(xs); h = np.concatenate(hs)
    return float(x.max() - x.min()), float(h.max() - h.min())


def render_one(tid, out_dir, spp=16):
    spec = SPECS[tid]
    t0 = time.time()
    sc = new_scene()
    tk.make_cam(sc, tk.W, tk.H, 0.0, 0.0, 4.2)
    pvkit.PIXEL[0] = True
    tk.setup_palette(spec)
    pp.reseed(spec['seed'])
    b = MB('T_' + tid, 'Trees')
    tk.build_tree(b, tk.CURP, spec)
    b.done()
    bpy.context.view_layer.update()
    bw, bh = mesh_bounds_px()
    # final sprite = fitted mesh bbox + ~9 px (outline 2 + grass/shadow) high, + ~3 px wide.
    # Fit height by scaling y/z and width by scaling x (yaw-0 camera keeps screen x == world x).
    target_h = spec['h'] - 9.0
    target_w = spec['w'] - 3.0
    sy = min(1.55, max(.65, target_h / max(bh, 1.0)))
    sx = min(1.45, max(.62, target_w / max(bw, 1.0)))
    for o in bpy.data.objects:
        if o.type == 'MESH':
            o.scale = (o.scale.x * sx, o.scale.y * sy, o.scale.z * sy)
    bpy.context.view_layer.update()
    tk.card_light()
    tk.setup_cycles(tk.W, tk.H, spp, transparent=True, exposure=-0.05)
    path = os.path.join(out_dir, tid)
    tk.render_px(path + '.npz', tk.W, tk.H, spp)
    bw2, bh2 = mesh_bounds_px()
    meta = dict(id=tid, fit_sx=round(sx, 4), fit_sy=round(sy, 4), raw_w_px=round(bw, 1), raw_h_px=round(bh, 1), fit_w_px=round(bw2, 1), fit_h_px=round(bh2, 1))
    with open(path + '.meta.json', 'w', encoding='utf-8') as f:
        json.dump(meta, f)
    print(f'RENDERED {tid} fit=({sx:.3f},{sy:.3f}) bbox={bw2:.0f}x{bh2:.0f} ({time.time() - t0:.1f}s)', flush=True)


def main():
    argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
    ap = argparse.ArgumentParser()
    ap.add_argument('--out', required=True)
    ap.add_argument('--ids', default='all')
    ap.add_argument('--spp', type=int, default=16)
    ap.add_argument('--worker', default='')
    A = ap.parse_args(argv)
    ids = list(SPECS) if A.ids == 'all' else [x for x in A.ids.split(',') if x]
    if A.worker:
        k, n = (int(x) for x in A.worker.split('/'))
        ids = [x for i, x in enumerate(ids) if i % n == k]
    os.makedirs(A.out, exist_ok=True)
    for tid in ids:
        if tid not in SPECS:
            raise SystemExit(f'unknown tree id {tid}')
        render_one(tid, A.out, A.spp)
    print('DONE', len(ids), 'trees', flush=True)


if __name__ == '__main__':
    main()
