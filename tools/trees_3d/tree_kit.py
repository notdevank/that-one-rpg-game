"""3/4 top-down 3D tree kit for the V7 hero trees (Blender side).

Trees are built in code with real volume, tapered trunks/boughs and screen-aligned
leaf-clump ellipsoids, then rendered orthographically from the front with the camera
pitched 45 deg down (3/4 top-down: yaw 0, elevation 45; 32 px/m horizontally,
22.627 px/m vertically). One render sample = one game pixel. The pixel post-stage
maps material passes onto the project's 5-tone ramps, adds the 1 px warm-umber
outline, 2D grass tufts and contact shadow.

Adapted from the nb3-pixel-scene-craft Road-1 living-scene pipeline, re-aimed at the
game's 3/4 top-down look instead of the skill's 2:1 isometric camera.
"""
import sys, os, math, json, random, argparse
HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.environ.get('NB3_SCENE_SKILL', '/home/devank/.dsh/skills/nb3-pixel-scene-craft')
KIT = os.environ.get('PVKIT') or os.path.join(SKILL, 'kit')
if KIT not in sys.path:
    sys.path.insert(0, KIT)
import bpy, pvkit, pvparts as pp
from pvkit import MB, new_scene, flat, leaves, setup_cycles, Vector, UP
from pvsolo import card_light
from pvpix import render_px

W = H = 384
PXM = 32.0
ELEV = math.radians(45.0)
ZPX = PXM * math.cos(ELEV)
ACCENT = {}


def hx(c):
    return '#%02x%02x%02x' % (int(c[0]), int(c[1]), int(c[2]))


CURP = {}


def setup_palette(spec):
    global CURP
    P = pp.pal()
    r = spec['ramp']
    def mixc(a, b, f):
        return [int(round(a[i] * (1 - f) + b[i] * f)) for i in range(3)]
    P['leaf'] = leaves('leaf_body', hx(r[2]), hx(r[3]), hx(r[4]))
    P['leaf_lt'] = leaves('leaf_light', hx(r[3]), hx(r[4]), hx(mixc(r[4], [255, 255, 225], .18)))
    P['leaf_dk'] = leaves('leaf_dark', hx(r[1]), hx(r[2]), hx(r[3]))
    P['leaf_in'] = flat('leaf_heart', hx(mixc(r[1], r[2], .55)), vary=.03)
    P['sunv'] = (-.35, -.6, .72)
    bark = spec['bark']
    P['bark'] = flat('wood_bark', hx(bark[2]), vary=.05)
    P['bark_lt'] = flat('wood_bark_lt', hx(bark[3]), vary=.05)
    P['bark_dk'] = flat('wood_bark_dk', hx(bark[1]), vary=.05)
    P['bark_deep'] = flat('wood_bark_deep', hx(bark[0]), vary=0)
    P['leaf_stem'] = flat('leaf_stem', hx(r[1]), vary=.04)
    if spec.get('snow'):
        s = spec['snow']
        P['snow'] = leaves('snow_drift', hx(s[1]), hx(s[2]), hx(s[3]))
        P['snow_lt'] = flat('snow_top', hx(s[4]), vary=.01)
        P['snow_dk'] = flat('snow_shade', hx(s[0]), vary=.02)
    if spec.get('moss'):
        m = spec['moss']
        P['moss'] = leaves('moss_patch', hx(m[1]), hx(m[2]), hx(m[3]))
        P['moss_dk'] = flat('moss_deep', hx(m[0]), vary=.02)
    g = spec.get('grass') or r
    P['grass'] = leaves('leaf_grass', hx(g[1]), hx(g[2]), hx(g[3]))
    P['grass_lt'] = flat('leaf_grass_lt', hx(g[3]), vary=.02)
    P['grass_dk'] = flat('leaf_grass_dk', hx(g[1]), vary=.02)
    if spec.get('accent'):
        a = spec['accent']
        P['accent'] = flat('petal_accent', hx(a), vary=0)
        P['accent_lt'] = flat('petal_accent_lt', hx([min(255, x + 45) for x in a]), vary=0)
        P['accent_dk'] = flat('petal_accent_dk', hx([int(x * .62) for x in a]), vary=0)
    CURP = P
    ACCENT.clear()
    if spec.get('accent') and spec.get('accent_mode') and spec.get('accent_count', 0) > 0:
        ACCENT.update(mode=spec['accent_mode'], count=int(spec['accent_count']))
    return P


def _mat(m):
    return CURP[m] if isinstance(m, str) else m


def limb(b, pts, radii, mat, n=8, smooth=True, cap=True):
    """tapered limb through 3D points; radii scalar or list"""
    mat = _mat(mat)
    pts = [Vector(p) for p in pts]
    if not isinstance(radii, (list, tuple)):
        radii = [radii] * len(pts)
    rings = []
    for i, p in enumerate(pts):
        d = pts[min(i + 1, len(pts) - 1)] - pts[max(i - 1, 0)]
        d = d.normalized() if d.length > 1e-6 else Vector((0, 0, 1))
        a = d.cross(UP)
        a = a.normalized() if a.length > 1e-3 else Vector((1, 0, 0))
        c = d.cross(a).normalized()
        rr = radii[i]
        rings.append([p + a * rr * math.cos(2 * math.pi * k / n) + c * rr * math.sin(2 * math.pi * k / n) for k in range(n)])
    for i in range(len(rings) - 1):
        for k in range(n):
            j = (k + 1) % n
            b.face([rings[i][k], rings[i + 1][k], rings[i + 1][j], rings[i][j]], mat, smooth)
    if cap:
        b.face(list(reversed(rings[-1])), mat)
        b.face(rings[0], mat)


def leaf_quad(b, base, tip, width, mat, up=(0, 0, 1), fold=0.12, bend=0.0):
    """lanceolate leaf card from base to tip"""
    mat = _mat(mat)
    base, tip = Vector(base), Vector(tip)
    f = tip - base
    L = f.length
    if L < 1e-5:
        return
    f = f / L
    upv = Vector(up).normalized()
    side = f.cross(upv)
    if side.length < 1e-3:
        side = Vector((1, 0, 0))
    side.normalize()
    nrm = side.cross(f).normalized()
    mid = base + f * (L * .46) + Vector((0, 0, -bend * L)) + nrm * (fold * width)
    w2 = width * .5
    lp = mid + side * w2
    rp = mid - side * w2
    # two-sided quads: base-rib-lp and rib-tip-lp ...
    b.face([base - nrm * 0.0007, lp - nrm * 0.0007, mid - nrm * 0.0007], mat)
    b.face([mid - nrm * 0.0007, lp - nrm * 0.0007, tip - nrm * 0.0007], mat)
    b.face([base - nrm * 0.0007, mid - nrm * 0.0007, rp - nrm * 0.0007], mat)
    b.face([mid - nrm * 0.0007, tip - nrm * 0.0007, rp - nrm * 0.0007], mat)


def leaf_mats(P, kind='leaf'):
    if kind == 'leaf':
        return ('leaf', 'leaf', 'leaf_lt', 'leaf_dk', 'leaf_in')
    if kind == 'grass':
        return ('grass', 'grass', 'grass_lt', 'grass_dk', 'grass_dk')
    if kind == 'snow':
        return ('snow', 'snow', 'snow_lt', 'snow_dk', 'snow_dk')
    if kind == 'moss':
        return ('moss', 'moss', 'moss', 'moss_dk', 'moss_dk')
    return ('leaf', 'leaf', 'leaf_lt', 'leaf_dk', 'leaf_in')



def build_palm(b, P, spec):
    """3/4 top-down palm: curved trunk + radial saucer crown of feather fronds."""
    Wpx, Hpx = spec['w'], spec['h']
    H_px = Hpx - 7
    lean = spec.get('lean_dir', 1)
    L = Wpx / 64.0 * 1.06          # frond length in metres (screen half-width ~ Wpx/2)
    crown_h_px = H_px * (spec.get('trunk_frac', .64) + .08)
    crown_z = crown_h_px / ZPX
    crown = Vector((lean * Wpx * .055 / 32.0, 0.0, crown_z))
    base = Vector((0, 0, -.04))
    # curved trunk
    pts = []
    for i in range(8):
        t = i / 7
        p = base.lerp(crown, t)
        p.x += lean * (Wpx * .045 / 32.0) * math.sin(t * math.pi) * (1 if t < .8 else 0)
        p.y += .06 * math.sin(t * math.pi)
        pts.append(p)
    radii = [.21 - .085 * (i / 7) for i in range(8)]
    limb(b, pts, radii, P['bark'], n=10)
    for i in range(2, 7):
        p = pts[i]; r = radii[i] + .022
        limb(b, [Vector((p.x, p.y, p.z - .05)), Vector((p.x, p.y, p.z + .04))], [r, r * .94], P['bark_dk'], n=10)
    ell_ball(b, lw(0, 0, -.02), .26, .22, .12, P['bark_dk'], n=10, rings=4)
    # fruit cluster under crown
    fm = P.get('accent', P.get('bark_lt', P['bark']))
    for i in range(5):
        a = i * 1.31 + .3
        rr = .15 + .05 * (i % 2)
        b.ball((crown.x + rr * math.cos(a), crown.y + rr * math.sin(a), crown.z - .24 - .05 * (i % 3)), .115, fm, n=7)
    rng = random.Random(spec['seed'])
    sun = Vector((-.55, -.25, .80)).normalized()
    n_fronds = int(spec.get('fronds', 9))
    for fi in range(n_fronds):
        ang = fi * 2 * math.pi / n_fronds + rng.uniform(-.17, .17) + .35
        ca, sa = math.cos(ang), math.sin(ang)
        d = Vector((ca, sa, 0))
        side = Vector((-sa, ca, 0))
        Lf = L * rng.uniform(.86, 1.08)
        # saucer profile: gentle rise then droop, front fronds droop a little more
        front = max(0.0, -d.y)
        lift = Lf * rng.uniform(.13, .24)
        drop = Lf * (rng.uniform(.20, .34) + .16 * front)
        def fp(t):
            return crown + d * (Lf * t) + Vector((0, 0, lift * math.sin(math.pi * t) - drop * (t ** 1.9)))
        stem_pts = [fp(t) for t in (0, .1, .25, .42, .6, .78, .92, 1.0)]
        limb(b, stem_pts, [.06, .054, .046, .039, .031, .023, .015, .009], 'leaf_stem', n=5)
        # a broad central blade plus many wide leaflets, nearly flat so they read from 3/4 above
        nst = 19
        dot_sun = Vector((ca, sa, 0)).dot(sun)
        for si in range(nst):
            t = .10 + .88 * si / (nst - 1)
            p = fp(t)
            q = fp(min(1.0, t + .025))
            tang = (q - p).normalized()
            prof = math.sin(math.pi * min(1.0, t * .95 + .025)) ** .50
            llen = Lf * (.30 * prof + .055)
            for sg in (-1, 1):
                down = .05 + .30 * t
                tip = p + side * (sg * llen) + tang * (llen * .30) + Vector((0, 0, -llen * down))
                h = math.sin(fi * 12.9 + si * 2.3 + sg * 1.7)
                if fi % 3 == 0 and si % 2 == 0:
                    mat = 'leaf_lt' if h > -.2 else 'leaf'
                elif dot_sun < -.25:
                    mat = 'leaf_dk' if h < .35 else 'leaf'
                elif h > .35:
                    mat = 'leaf_lt'
                elif h < -.4:
                    mat = 'leaf_dk'
                else:
                    mat = 'leaf'
                leaf_quad(b, p, tip, .21, mat, up=(0, 0, 1), fold=.10, bend=.03)
        # a short terminal blade at the frond tip
        tip0 = fp(.96); tip1 = fp(1.0) + d * (Lf * .05) + Vector((0, 0, -.03))
        leaf_quad(b, tip0, tip1, .18, 'leaf_lt', fold=.06)



ER = Vector((1, 0, 0))
EF = Vector((0, -1, 0))
EZ = Vector((0, 0, 1))
_SPEC_FILE = os.path.join(HERE, 'tree_specs.json')
LAYOUTS = json.load(open(_SPEC_FILE, encoding='utf-8')) if os.path.exists(_SPEC_FILE) else {'layouts': {}, 'aliases': {}}


def lw(u, v, z):
    return ER * u + EF * v + EZ * z


def ell_ball(b, c, ru, rv, rz, mat, n=10, rings=6):
    rows = []
    for i in range(rings + 1):
        th = math.pi * i / rings
        rows.append([c + lw(ru * math.sin(th) * math.cos(2 * math.pi * k / n),
                            rv * math.sin(th) * math.sin(2 * math.pi * k / n),
                            rz * math.cos(th)) for k in range(n)])
    for i in range(rings):
        for k in range(n):
            j = (k + 1) % n
            q = [rows[i][k], rows[i][j], rows[i + 1][j], rows[i + 1][k]]
            if i == 0:
                q = [q[0], q[2], q[3]]
            if i == rings - 1:
                q = q[:3]
            b.face(q, mat, True)


def card_w(b, cw, nw, s, mat):
    n = nw.normalized() if nw.length > 1e-3 else Vector((0, 0, 1))
    u = n.orthogonal().normalized()
    v = n.cross(u)
    a = pp.rnd.random() * math.pi
    u2 = u * math.cos(a) + v * math.sin(a)
    v2 = v * math.cos(a) - u * math.sin(a)
    b.face([cw - u2 * s, cw + v2 * s * .7, cw + u2 * s, cw - v2 * s * .7], mat)


def foliage_w(b, P, c_loc, Ru, Rv, Rz, n=300, s=.15, ms=('leaf', 'leaf', 'leaf_lt', 'leaf_dk', 'leaf_in'), core=True):
    """screen-aligned ellipsoid clump; c_loc=(u,v,z) local world coords"""
    Lw = Vector(P.get('sunv', (-.35, -.6, .72))).normalized()
    Ll = Vector((Lw.dot(ER), Lw.dot(EF), Lw.dot(EZ)))
    c = Vector(c_loc)
    Rvec = Vector((Ru, Rv, Rz))
    R = (Ru + Rv + Rz) / 3.0
    heart = P[ms[4] if len(ms) > 4 else 'core']
    k = 4 if R < .36 else 6 if R < .62 else 8 if R < .95 else 11
    cl = []
    for i in range(k):
        z = 1 - 1.62 * (i + .5) / k
        a = i * 2.39996 + pp.rnd.uniform(-.35, .35)
        q = math.sqrt(max(0, 1 - z * z))
        d = Vector((q * math.cos(a) * Ru, q * math.sin(a) * Rv, z * Rz))
        sc = pp.rnd.uniform(.46, .60)
        cl.append((c + d * .55, Vector((Ru * sc, Rv * sc, Rz * sc))))
    if core:
        cw = lw(c.x, c.y, c.z)
        ell_ball(b, cw, Ru * .70, Rv * .70, Rz * .70, heart, n=10, rings=6)
        for q, cr in cl:
            ell_ball(b, lw(q.x, q.y, q.z), cr.x * .88, cr.y * .88, cr.z * .80, heart, n=9, rings=5)
    per = max(10, int(n * 2.1 / k))
    for j, (q, cr) in enumerate(cl):
        b.begin()
        for _ in range(per):
            z = pp.rnd.uniform(-.62, 1)
            a = pp.rnd.random() * 2 * math.pi
            e = math.sqrt(max(0, 1 - z * z))
            d = Vector((e * math.cos(a), e * math.sin(a), z))
            pt = q + Vector((d.x * cr.x, d.y * cr.y, d.z * cr.z)) * pp.rnd.uniform(.92, 1.10)
            skip = False
            for jj, (o, rr) in enumerate(cl):
                if jj == j:
                    continue
                dv = Vector(((pt.x - o.x) / max(rr.x, 1e-4), (pt.y - o.y) / max(rr.y, 1e-4), (pt.z - o.z) / max(rr.z, 1e-4)))
                if dv.length < .90:
                    skip = True
                    break
            if skip:
                continue
            rel = Vector((pt.x - c.x, pt.y - c.y, pt.z - c.z))
            t = d.dot(Ll) * .72 + Vector((rel.x / max(Ru, 1e-4), rel.y / max(Rv, 1e-4), rel.z / max(Rz, 1e-4))).dot(Ll) * .36 + pp.rnd.gauss(0, .10)
            m = ms[2] if t > .58 else ms[0] if t > .12 else ms[3]
            nrm_l = Vector((d.x + pp.rnd.gauss(0, .24), d.y + pp.rnd.gauss(0, .24), d.z + pp.rnd.gauss(0, .24)))
            nw = lw(nrm_l.x, nrm_l.y, nrm_l.z)
            cw = lw(pt.x, pt.y, pt.z)
            if ACCENT.get('mode') == 'blossoms' and pp.rnd.random() < .045 and 'accent' in P:
                m = 'accent_lt' if pp.rnd.random() < .55 else 'accent'
                card_w(b, cw, nw, s * pp.rnd.uniform(.52, .82), P[m])
            else:
                card_w(b, cw, nw, s * pp.rnd.uniform(.46, .80), P[m])
        b.end()
    if ACCENT.get('mode') == 'berries' and 'accent' in P:
        tries = max(1, int(n * .035 * ACCENT.get('count', 6) / 6.0))
        for _ in range(tries):
            q, cr = cl[-1] if len(cl) == 1 else cl[pp.rnd.randrange(len(cl))]
            z = pp.rnd.uniform(-.35, .95)
            a = pp.rnd.random() * 2 * math.pi
            e = math.sqrt(max(0, 1 - z * z))
            pb = q + Vector((e * math.cos(a) * cr.x * 1.03, e * math.sin(a) * cr.y * 1.03, z * cr.z * 1.03))
            cw = lw(pb.x, pb.y, pb.z)
            rr = pp.rnd.uniform(.045, .07)
            ell_ball(b, cw, rr, rr, rr, P['accent_lt' if pp.rnd.random() < .45 else 'accent'], n=6, rings=4)


def layout_shape(shape):
    lay = LAYOUTS['layouts']
    key = shape if shape in lay else LAYOUTS['aliases'].get(shape, 'oak')
    return lay[key]


def build_broadleaf_layout(b, P, spec):
    if spec.get('fn') == 'rainforest_giant':
        shape = spec.get('style') if spec.get('style') in LAYOUTS['layouts'] else 'kapok'
    else:
        shape = spec.get('shape', 'oak')
    twin = bool(spec.get('twin'))
    bark, bark_lt, bark_dk = P['bark'], P['bark_lt'], P['bark_dk']
    rng = random.Random(spec['seed'] + 91)
    cw_ = spec.get('crown_w', .88)
    ch_ = spec.get('crown_h', .76)
    top = spec.get('top', .50)
    Wpx = spec['w']
    Hpx = spec['h']
    # root mound and flare
    foot_px = 8.6 * (Wpx / 100.0) * spec.get('trunk_scale', 1.0)
    foot_m = max(.12, foot_px / 32.0)
    ell_ball(b, lw(0, 0, -.03), foot_m * 1.32, foot_m * 1.18, max(.11, foot_m * .30), bark, n=12, rings=5)

    def one_crown(bx_px, phase, scale):
        lay = layout_shape(shape)
        design_h = Hpx
        H_px = design_h - 7
        crx_px = 0.5 * cw_ * Wpx * .966 * scale
        cry_px = 0.5 * ch_ * H_px * scale
        if twin:
            crx_px = .5 * cw_ * Wpx * .59 * scale
            cry_px = .5 * ch_ * H_px * .80 * scale
            ccx_px = bx_px + (0.165 * Wpx if phase else 0.0) - (0.165 * Wpx if not phase else 0.0)
        else:
            ccx_px = bx_px
        crown_z_px = H_px - 2 - cry_px - .025 * H_px
        depth_m = (crx_px / 32.0) * .70
        spots = []
        for part, dr in (('back', (-1.0, -.55)), ('lobes', (-.35, .35)), ('skirt', (.35, .75)), ('brows', (.1, .5))):
            if part not in lay:
                continue
            for (fx, fy, rxf, ryf, body) in lay[part]:
                fx2 = fx + rng.uniform(-.03, .03)
                fy2 = fy + rng.uniform(-.03, .03)
                Sx = fx2 * crx_px + (ccx_px - bx_px)
                Sy = fy2 * cry_px
                v = rng.uniform(*dr) * depth_m
                if part == 'skirt':
                    v = rng.uniform(dr[0], dr[1]) * depth_m * 1.1
                if part == 'lobes' and abs(fx2) < .22 and fy2 > -.42:
                    v = min(v, -depth_m * .38)
                z_w = (crown_z_px - Sy) / ZPX + v
                u_w = Sx / 32.0
                boost = 1.06 if part != 'back' else 1.09
                Ru = (rxf * crx_px / 32.0) * rng.uniform(.96, 1.06) * boost * (1 + .08 * max(-1, min(1, fy)))
                Ry_px = ryf * cry_px * rng.uniform(.96, 1.06) * boost * (1 + .04 * max(-1, min(1, fy)))
                Rz = Ry_px / ZPX * rng.uniform(.68, .78)
                vert_left = max(1.0, (Ry_px * .98) ** 2 - (ZPX * Rz) ** 2)
                Rv = math.sqrt(vert_left) / ZPX
                ncards = int(max(72, (400 * (Ru * Ru + Rv * Rz) + 55) * (1.0 if part != 'back' else .80)))
                spots.append((u_w, v, z_w, Ru, Rv, Rz, ncards, part, body))
        # draw foliage in V6 layer order
        for (u_w, v, z_w, Ru, Rv, Rz, ncards, part, body) in spots:
            s = .145 * (0.88 + 0.22 * min(1.5, Ru / .8))
            foliage_w(b, P, (u_w, v, z_w), Ru, Rv, Rz, n=ncards, s=s, ms=leaf_mats(P), core=True)
        # trunk reaches a clear Y-fork in the crown window
        fork_z = H_px * top / ZPX
        tx = bx_px / 32.0
        fork = Vector((tx, 0, fork_z))
        # visible principal fork limbs (a Y rising into the crown)
        bend = spec.get('bend', 1.0)
        lean = spec.get('lean', 0.0)
        tp = []
        for i, f in enumerate((0, .1, .24, .42, .64, .82, 1.0)):
            sx = lean * Wpx * (f ** 1.45) + bend * 2.3 * (math.sin(f * math.pi * 1.15 + .25) - math.sin(.25))
            x = tx + sx / 32.0
            y = -depth_m * .08 * math.sin(f * math.pi)
            tp.append((x, y, fork_z * f - .05 * (1 - f)))
        r0 = foot_m
        prof = [1.06, .98, .85, .72, .61, .51, .41]
        limb(b, tp, [r0 * p for p in prof], bark, n=10)
        ftx = tp[-1][0]
        fvy = tp[-1][1]
        arm_u = Wpx * .078 / 32.0
        arm_z_px = H_px * .17
        ra0 = max(.075, r0 * .31)
        for side in (-1, 1):
            su = 1.04 if side < 0 else .92
            sz = .94 if side < 0 else 1.06
            p0 = Vector((ftx, fvy, fork_z - .14))
            p1 = Vector((ftx + side * arm_u * .26 * su, fvy - .02, fork_z + (arm_z_px * .36 * sz) / ZPX))
            p2 = Vector((ftx + side * arm_u * .66 * su, fvy - .06, fork_z + (arm_z_px * .74 * sz) / ZPX))
            p3 = Vector((ftx + side * arm_u * su, fvy - .14, fork_z + (arm_z_px * sz) / ZPX))
            limb(b, [p0, p1, p2, p3], [ra0, ra0 * .84, ra0 * .58, ra0 * .26], bark, n=8)
        # bark ridges on the visible lower trunk
        for i, a in enumerate((.4, 1.9, 3.5, 4.9)):
            ca, sa = math.cos(a), math.sin(a)
            pts = []
            for f in (.07, .20, .38, .58, .78):
                sx = lean * Wpx * (f ** 1.45) + bend * 2.3 * (math.sin(f * math.pi * 1.15 + .25) - math.sin(.25))
                rad = r0 * (1.0 - .56 * f) * (.86 + .10 * math.sin(f * 3.2 + i))
                pts.append((tx + sx / 32.0 + ca * rad, .035 + sa * rad, fork_z * f))
            limb(b, pts, [foot_m * .11, foot_m * .10, foot_m * .085, foot_m * .06, foot_m * .035],
                 bark_lt if i % 2 == 0 else bark_dk, n=5)

    if twin:
        one_crown(-Wpx * .10, 0, .80)
        one_crown(Wpx * .06, 1, .88)
    else:
        one_crown(0, 0, 1.0)
    if spec.get('moss') is not None:
        add_moss(b, P, spec, Wpx, Hpx)
    nv = int(spec.get('vines', 0) or 0)
    if nv > 0:
        add_vines(b, P, spec, Wpx, Hpx, nv, rng)
    # ground dressing (grass tufts, fallen leaves, pebbles) is stamped on the pixel grid in post



def clump_screen(b, P, x_px, h_px, v, rx_px, ry_px, ncards, s, ms, rz_frac=.76, core=True):
    """Place a screen-aligned foliage clump: x px right of base, h px above base, depth v toward camera."""
    u = x_px / 32.0
    z = h_px / ZPX + v
    Ru = rx_px / 32.0
    Rz = ry_px / ZPX * rz_frac
    vert_left = max(1.0, (ry_px * .98) ** 2 - (ZPX * Rz) ** 2)
    Rv = math.sqrt(vert_left) / ZPX
    foliage_w(b, P, (u, v, z), Ru, Rv, Rz, n=ncards, s=s, ms=ms, core=core)


def build_conifer_layout(b, P, spec):
    style = spec.get('style', 'spruce')
    snow = spec.get('snow') is not None
    moss = spec.get('moss') is not None
    bark, bark_dk = P['bark'], P['bark_dk']
    rng = random.Random(spec['seed'] + 17)
    Wpx, Hpx = spec['w'], spec['h']
    Wcfg = Wpx * .82
    H_px = Hpx - 7
    top_f = {'fir': .936, 'larch': .946, 'cypress': .958}.get(style, .962)
    crown_bottom_px = .19 * H_px
    crown_top_px = H_px * (top_f - .03)
    k2 = Wcfg / 100.0
    slender = spec.get('slender', 1.0)
    gap = spec.get('gap', 0.0)
    n_tiers = max(5, min(10, int((crown_bottom_px - crown_top_px) / (-13.0 * k2)) if crown_bottom_px < crown_top_px else 8))
    # V6 n formula: (crown_bottom - crown_top)/(13*k2) using canvas down coords; positive spacing
    n_tiers = max(5, min(10, int((crown_top_px - crown_bottom_px) / (13.0 * k2))))
    spacing_px = (crown_top_px - crown_bottom_px) / max(1, n_tiers - 1)
    foot_px = max(2.8, 4.5 * k2)
    foot_m = foot_px / 32.0 * 1.25
    # trunk
    lead = rng.uniform(-.03, .03) * Wpx
    trunk_top_px = crown_top_px + 2.0
    tp = []
    for f in (0, .04, .12, .28, .5, .74, 1.0):
        x = lead * (f ** 1.4) / 32.0 + .015 * math.sin(f * 7.0) * k2
        y = .02 * math.sin(f * 4.0)
        tp.append((x, y, trunk_top_px * f / ZPX - .04 * (1 - f)))
    prof = [1.08, 1.0, .74, .60, .50, .42, .30]
    limb(b, tp, [foot_m * p for p in prof], bark, n=10)
    ell_ball(b, lw(0, 0, -.02), foot_m * 1.25, foot_m * 1.12, foot_m * .36, bark, n=10, rings=4)
    # tiers bottom -> top
    spots = []
    for ti in range(n_tiers):
        f = ti / max(1, n_tiers - 1)
        h0_px = crown_bottom_px + f * (crown_top_px - crown_bottom_px)
        if style == 'fir':
            prof_f, arm_p, slim = (1.0 - f ** 2.05) * .93 + .07, .94, 1.06
        elif style == 'larch':
            prof_f, arm_p, slim = (1.0 - f ** 1.42) * .95 + .05, .52, .90
        elif style == 'cypress':
            prof_f, arm_p, slim = (1.0 - f ** 1.16) * .96 + .04, .80, .92
        else:
            prof_f, arm_p, slim = (1.0 - f ** 1.50) * .94 + .06, .88, 1.0
        half = max(4.2, .515 * Wcfg * prof_f * slender * slim * rng.uniform(.90, 1.06))
        xc = lead * (1.0 - f) + rng.uniform(-.018, .018) * Wpx
        ry_px = max(4.4, spacing_px * rng.uniform(.70, .82))
        body = 2 if f > .30 else 1
        arms = [(0.0, 0.0, 1.0, 1.0)]
        if rng.random() < arm_p and f < .97:
            arms.append((-.46, .18, .62, .78))
        if rng.random() < arm_p and f < .97:
            arms.append((.46, .21, .62, .78))
        if rng.random() < arm_p * .6 and f < .70:
            arms.append((-rng.uniform(.68, .84), .34, .48, .60))
        if rng.random() < arm_p * .6 and f < .70:
            arms.append((rng.uniform(.68, .84), .34, .48, .60))
        if style == 'larch' or gap > 0.0:
            if rng.random() < .55:
                arms = arms[:1]
            else:
                arms = arms[:2]
        depth_m = (half / 32.0) * .65
        for ax, ay, arx, ary in arms[1:] + [arms[0]]:
            x_px = xc + ax * half
            h_px = h0_px - ay * ry_px + rng.uniform(-.8, .8)
            rx_px = half * arx * rng.uniform(.92, 1.04)
            ry2 = ry_px * ary * rng.uniform(.92, 1.04)
            v = rng.uniform(-.25, .20) * depth_m + (ax * -.1 * depth_m)
            ncards = int(max(78, (430 * ((rx_px / 32.0) ** 2) * .9) + 60))
            s = .145 * (0.86 + .20 * min(1.6, (rx_px / 32.0) / .7))
            clump_screen(b, P, x_px, h_px, v, rx_px, ry2, ncards, s, leaf_mats(P))
            spots.append((x_px, h_px, v, rx_px, ry2, body))
    # apex tuft
    ax_px = lead * .2
    ay_px = crown_top_px + 1.2
    if style == 'fir': arx, ary = max(5.2, .075 * Wcfg), max(4.0, spacing_px * .60)
    elif style == 'cypress': arx, ary = max(3.6, .044 * Wcfg), max(3.2, spacing_px * .44)
    elif style == 'larch': arx, ary = max(3.8, .048 * Wcfg), max(3.2, spacing_px * .46)
    else: arx, ary = max(4.4, .060 * Wcfg), max(3.3, spacing_px * .48)
    clump_screen(b, P, ax_px, ay_px + .8, -.3 * ((arx / 32.0) * .6), arx * 1.18, ary, int(max(90, 300 * (arx / 32.0) ** 2 + 50)), .14, leaf_mats(P))
    spots.append((ax_px, ay_px, 0.0, arx * 1.18, ary, 3))
    # snow pads on upper boughs
    if snow:
        for si, (sx, sh, sv, rx, ry, body) in enumerate(spots):
            if body < 2 or rng.random() > .80:
                continue
            clump_screen(b, P, sx - rx * .10, sh + ry * .44 + 1.2, sv + .04, rx * .80, ry * .56,
                         int(max(60, 300 * ((rx * .80) / 32.0) ** 2)), .135, leaf_mats(P, 'snow'), rz_frac=.36)
    if moss:
        clump_screen(b, P, -foot_px * .45, foot_px * .35, .06, foot_px * .78, foot_px * .55, 60, .105, leaf_mats(P, 'moss'))
        clump_screen(b, P, foot_px * .78, foot_px * .28, .08, foot_px * .62, foot_px * .45, 48, .10, leaf_mats(P, 'moss'))


# ---------------------------------------------------------------------------
# small shared dressing: moss + hanging vines
# ---------------------------------------------------------------------------
def add_moss(b, P, spec, Wpx, Hpx):
    if 'moss' not in P:
        return
    rng = random.Random(spec['seed'] + 71)
    hw = max(10.0, Wpx * .10)
    for side in (-1, 1):
        clump_screen(b, P, side * rng.uniform(.55, 1.0) * hw, max(4.0, Hpx * .025), .10,
                     rng.uniform(.06, .09) * Wpx, rng.uniform(.035, .055) * Hpx,
                     70, .11, leaf_mats(P, 'moss'), rz_frac=.55)


def add_vines(b, P, spec, Wpx, Hpx, count, rng, span=.42, top=(.54, .76), length=(.22, .40), size=1.0):
    """hanging leafy strands from the canopy rim (front and sides)."""
    for k in range(count):
        x = rng.uniform(-span, span) * Wpx
        h0 = Hpx * rng.uniform(*top)
        ln = Hpx * rng.uniform(*length)
        v = rng.uniform(-.5, 1.0) * (Wpx / 32.0) * .28
        segs = 5
        for j in range(segs):
            f = j / (segs - 1)
            h = h0 - f * ln
            if h < Hpx * .12:
                break
            xw = x + math.sin(f * 4.0 + k * 1.7) * 4.0 + rng.uniform(-1.5, 1.5)
            rx = size * (10.5 - 3.0 * f + rng.uniform(-1.5, 1.5)) * (Wpx / 170.0 + .35)
            ry = size * (12.0 - 2.5 * f + rng.uniform(-1.2, 1.2)) * (Wpx / 170.0 + .35)
            ncards = int(max(34, 160 * (rx / 32.0) ** 2 + 30))
            clump_screen(b, P, xw, h, v + rng.uniform(-.06, .06), rx, ry, ncards, .105, leaf_mats(P), rz_frac=.72)



# ---------------------------------------------------------------------------
# camera, screen-space helpers, and the remaining species archetypes
# ---------------------------------------------------------------------------
def make_cam(scene, w, h, cx=0.0, cy=0.0, cz=4.2, elev=ELEV):
    """3/4 top-down orthographic camera: front view (yaw 0), pitched down by elev."""
    cam = bpy.data.cameras.new('GameCamera')
    cam.type = 'ORTHO'
    cam.ortho_scale = max(w, h) / PXM
    cam.clip_start, cam.clip_end = 0.1, 600
    ob = bpy.data.objects.new('GameCamera', cam)
    ce, se = math.cos(elev), math.sin(elev)
    ob.location = (cx, cy - ce * 200.0, cz + se * 200.0)
    ob.rotation_euler = (math.pi / 2 - elev, 0.0, 0.0)
    scene.collection.objects.link(ob)
    scene.camera = ob
    return ob


def pt_s(x_px, h_px, v=0.0):
    """world point from screen coords: x px right of base, h px above base, v m toward camera."""
    return lw(x_px / 32.0, v, h_px / ZPX + v)


def _limb_s(b, pts_px, radii, mat, n=8):
    limb(b, [pt_s(x, h, v) for (x, h, v) in pts_px], radii, mat, n=n)


def _pad_clump(b, P, x_px, h_px, v, rx_px, ry_px, mats, s=.15, nscale=420, rz_frac=.62, core=True):
    ncards = int(max(64, nscale * ((rx_px / 32.0) ** 2) + 50))
    clump_screen(b, P, x_px, h_px, v, rx_px, ry_px, ncards, s, mats, rz_frac=rz_frac, core=core)


def _add_pad_snow(b, P, x_px, h_px, v, rx_px, ry_px, prob=.8, mats=None):
    if mats is None:
        mats = leaf_mats(P, 'snow')
    if pp.rnd.random() > prob:
        return
    clump_screen(b, P, x_px - rx_px * .08, h_px + ry_px * .42 + 1.0, v + .02, rx_px * .72, ry_px * .56,
                 int(max(44, 250 * ((rx_px * .72) / 32.0) ** 2)), .13, mats, rz_frac=.40)


def build_pad_pine(b, P, spec):
    Wpx, Hpx = spec['w'], spec['h']
    H = Hpx - 7
    k2 = Wpx * .965 / 100.0
    rng = random.Random(spec['seed'] + 23)
    wind = spec.get('wind', 0.0)
    cw = spec.get('crown_w', .92)
    top_h, bot_h = H * .90, H * .42
    cc_h = .5 * (top_h + bot_h); cry = .5 * (top_h - bot_h)
    crx = .5 * cw * Wpx * 1.02; ccx = wind * .06 * Wpx
    pads = [(-.54, -.28, .36, .36, 2), (.50, -.42, .34, .34, 2), (.05, -.68, .34, .34, 3),
            (-.68, .30, .34, .36, 2), (.62, .18, .32, .34, 1), (-.16, .02, .32, .32, 2), (.26, .60, .30, .32, 1)]
    foot_m = max(.10, max(2.8, 4.5 * k2) * 1.2 / 32.0)
    # tall bare S-curved trunk
    xs = [0, .02, .08, .28 + wind * .10, .22 + wind * .20, .02 + wind * .26, -.08 + wind * .30, .0 + wind * .34]
    hs = [0, .05, .20, .40, .58, .74, .86, .93]
    tp = [(xs[i] * Wpx, hs[i] * H, 0) for i in range(len(hs))]
    prof = [1.15, 1.0, .78, .64, .54, .44, .32, .20]
    limb(b, [pt_s(*q) for q in tp], [foot_m * p for p in prof], P['bark'], n=10)
    ell_ball(b, pt_s(0, 0, 0), foot_m * 1.2, foot_m * 1.1, foot_m * .32, P['bark'], n=10, rings=4)
    # visible curved limbs to the outer pads
    for (fx, fy, rxf, ryf, body) in sorted(pads, key=lambda q: -abs(q[0]))[:4]:
        x = ccx + fx * crx; h = cc_h - fy * cry; v = rng.uniform(-.3, .3) * crx / 32.0 * .5
        tx = (wind * .22 + rng.uniform(-.04, .04)) * Wpx
        ty = max(.28 * H, h - ryf * cry * .75)
        limb(b, [pt_s(tx, ty, -.05), pt_s((tx + x) * .52, (ty + h) * .5 + 8, v * .5), pt_s(x * .86, h - ryf * cry * .2, v)],
             [max(.045, foot_m * .34), max(.032, foot_m * .24), .018], P['bark'], n=7)
    pads2 = []
    for (fx, fy, rxf, ryf, body) in sorted(pads, key=lambda q: (q[4], q[1])):
        x = ccx + (fx + rng.uniform(-.03, .03)) * crx
        h = cc_h - (fy + rng.uniform(-.03, .03)) * cry
        rx = rxf * crx * rng.uniform(.95, 1.06); ry = ryf * cry * rng.uniform(.95, 1.06)
        v = rng.uniform(-.35, .45) * (crx / 32.0) * .55
        _pad_clump(b, P, x, h, v, rx, ry, leaf_mats(P), s=.145, rz_frac=.58)
        pads2.append((x, h, v, rx, ry))
    if spec.get('snow') is not None:
        for (x, h, v, rx, ry) in pads2:
            _add_pad_snow(b, P, x, h, v, rx, ry, prob=.82)
    if spec.get('moss') is not None:
        add_moss(b, P, spec, Wpx, Hpx)


def build_wind_tree(b, P, spec):
    Wpx, Hpx = spec['w'], spec['h']
    H = Hpx - 7
    k2 = Wpx * .965 / 100.0
    rng = random.Random(spec['seed'] + 31)
    wd = spec.get('wind_dir', 1)
    crown_frac = spec.get('crown_frac', .72)
    trunk_h = spec.get('trunk_h', .52)
    trunk_r = spec.get('trunk_r', 5.6)
    tiers = int(spec.get('tiers', 3))
    top_h = trunk_h * H
    top_x = wd * .14 * Wpx
    foot_m = max(.10, trunk_r * k2 * 1.05 / 32.0)
    tr = [(0, 0, 0), (-wd * .008 * Wpx, .04 * H, 0), (-wd * .02 * Wpx, .12 * H, 0), (wd * .03 * Wpx, .26 * H, 0),
          (wd * .08 * Wpx, .40 * H, 0), (top_x, top_h, 0)]
    prof = [1.12, 1.0, .84, .70, .58, .42]
    _limb_s(b, tr, [foot_m * p for p in prof], P['bark'], n=10)
    ell_ball(b, pt_s(0, 0, 0), foot_m * 1.2, foot_m * 1.1, foot_m * .30, P['bark'], n=10, rings=4)
    crx = .52 * crown_frac * Wpx
    cry = .5 * crown_frac * H
    cch = top_h + cry * .62
    ccx = wd * .05 * Wpx
    items = [(0.62, 0.42, 0.42, 0.36, 1), (0.20, 0.56, 0.40, 0.38, 1), (-0.36, 0.42, 0.32, 0.36, 1),
             (0.78, -0.02, 0.40, 0.36, 2), (0.26, -0.22, 0.42, 0.42, 2), (-0.18, -0.34, 0.34, 0.40, 2),
             (-0.46, 0.02, 0.34, 0.38, 2), (0.52, 0.22, 0.34, 0.34, 2)]
    if tiers >= 4:
        items += [(0.86, 0.28, 0.34, 0.30, 1), (-0.60, -0.22, 0.28, 0.30, 2)]
    spots = []
    for (fx, fy, rxf, ryf, body) in items[: 5 + tiers * 2]:
        fxx = fx * wd
        x = ccx + (fxx + rng.uniform(-.03, .03)) * crx
        h = cch - (fy + rng.uniform(-.03, .03)) * cry
        rx = rxf * crx * rng.uniform(.93, 1.07); ry = ryf * cry * rng.uniform(.93, 1.07)
        v = rng.uniform(-.3, .35) * crx / 32.0 * .5
        _pad_clump(b, P, x, h, v, rx, ry, leaf_mats(P), s=.145, rz_frac=.66)
        spots.append((x, h, v, rx, ry, body))
    # two visible arching limbs into the leeward crown
    for fx in (wd * .55, -wd * .38):
        x = ccx + fx * crx; h = cch - .1 * cry
        limb(b, [pt_s(top_x * .8, top_h - .06 * H, -.04), pt_s((top_x + x) * .5, (top_h + h) * .5 + 6, -.02), pt_s(x * .88, h - 6, .0)],
             [max(.04, foot_m * .34), max(.028, foot_m * .22), .015], P['bark'], n=7)
    if spec.get('snow') is not None:
        for (x, h, v, rx, ry, body) in spots:
            _add_pad_snow(b, P, x, h, v, rx, ry, prob=.75)
    if spec.get('moss') is not None:
        add_moss(b, P, spec, Wpx, Hpx)


def build_acacia(b, P, spec):
    Wpx, Hpx = spec['w'], spec['h']
    H = Hpx - 7
    k2 = Wpx * .965 / 100.0
    rng = random.Random(spec['seed'] + 37)
    canopy_w = spec.get('canopy_w', .96)
    trunk_h = spec.get('trunk_h', .30)
    crx = .5 * canopy_w * Wpx
    foot_m = max(.12, max(3.6, 8.8 * k2) * .72 / 32.0)
    top_h = min(.42, trunk_h * .85) * H
    xs = [0, -.02 * Wpx, -.05 * Wpx, rng.uniform(-.04, .04) * Wpx, rng.uniform(-.05, .05) * Wpx, rng.uniform(-.05, .05) * Wpx]
    hs = [0, .06 * top_h / .3, .16 * top_h / .3, .34 * top_h / .3, .55 * top_h / .3, top_h * .92]
    hs = [min(H * .40, h) for h in hs]
    hs[-1] = top_h
    prof = [1.12, 1.0, .82, .70, .58, .46]
    limb(b, [pt_s(xs[i], hs[i], 0) for i in range(6)], [foot_m * p for p in prof], P['bark'], n=10)
    ell_ball(b, pt_s(0, 0, 0), foot_m * 1.25, foot_m * 1.12, foot_m * .32, P['bark'], n=10, rings=4)
    tx, th = xs[-1], hs[-1]
    # flat umbrella tiers (V6 acacia layout): (height, [fx...], rxf, ryf, body)
    tiers = [(.385 * H, [-.70, -.26, .22, .68], .27, .102, 1),
             (.515 * H, [-.40, .08, .52], .26, .094, 2),
             (.625 * H, [-.18, .28], .24, .086, 2),
             (.705 * H, [-.02], .21, .070, 3)]
    if spec.get('twin_tier'):
        tiers += [(.605 * H, [-.64, -.28], .22, .080, 3), (.485 * H, [.52, .84], .22, .082, 1)]
    spots = []
    for (hh, fxs, rxf, ryf, body) in tiers:
        for fx in fxs:
            x = (fx + rng.uniform(-.025, .025)) * crx
            h = hh + rng.uniform(-.02, .02) * H
            rx = rxf * crx * rng.uniform(.94, 1.06)
            ry = ryf * H * rng.uniform(.94, 1.06)
            v = rng.uniform(-.35, .40) * (crx / 32.0) * .45 + (.08 if body >= 2 else -.10) * (crx / 32.0)
            _pad_clump(b, P, x, h, v, rx, ry, leaf_mats(P), s=.14, rz_frac=.52, nscale=450)
            spots.append((x, h, v, rx, ry, body))
    # low fork limbs reaching out under the flat tiers
    for side, fxo, ho, ryo in ((-1, -.72, .43, .26), (1, .70, .40, .25), (0, .02, .52, .28), (-1, -.30, .55, .22)):
        x = fxo * crx; h = ho * H
        limb(b, [pt_s(tx, th - .04 * H, -.03), pt_s((tx + x) * .5, (th + h) * .5 + .04 * H, -.03), pt_s(x * .9, h - .02 * H, -.02)],
             [max(.055, foot_m * .40), max(.036, foot_m * .27), .016], P['bark'], n=7)


def build_baobab(b, P, spec):
    Wpx, Hpx = spec['w'], spec['h']
    H = Hpx - 7
    rng = random.Random(spec['seed'] + 41)
    foot_m = .102 * Wpx / 32.0 * .78
    belly_m = .135 * Wpx / 32.0 * .78
    # bottle trunk: flared foot -> fat belly around 0.12H -> tapering neck at 0.50H
    hs = [0, .03, .075, .12, .19, .27, .35, .43, .50]
    xs = [0, -.003 * Wpx, -.008 * Wpx, -.012 * Wpx, -.008 * Wpx, .004 * Wpx, .012 * Wpx, .006 * Wpx, -.006 * Wpx]
    rs = [foot_m, .108 * Wpx / 32.0 * .78, .120 * Wpx / 32.0 * .78, belly_m, belly_m * .98, .112 * Wpx / 32.0 * .78,
          .088 * Wpx / 32.0 * .78, .066 * Wpx / 32.0 * .78, .052 * Wpx / 32.0 * .78]
    limb(b, [pt_s(xs[i], hs[i] * H, 0) for i in range(len(hs))], rs, P['bark'], n=12)
    ell_ball(b, pt_s(0, 0, 0), foot_m * 1.25, foot_m * 1.12, foot_m * .28, P['bark'], n=10, rings=4)
    tx, th = xs[-1], hs[-1] * H
    # gnarled twig arms
    for (dx, dy, r0) in ((-.24, .17, .052), (.28, .18, .056), (.06, .24, .046), (-.10, .22, .042), (.46, .10, .038)):
        limb(b, [pt_s(tx, th - .03 * H, 0), pt_s(tx + dx * Wpx * .5, th + dy * H * .55, 0), pt_s(tx + dx * Wpx, th + dy * H, 0)],
             [r0, r0 * .66, .016], P['bark'], n=7)
    pads = [(-.24, .71, .21, .062, 2), (.10, .78, .23, .066, 2), (.33, .70, .18, .058, 1),
            (-.05, .63, .17, .056, 1), (.02, .86, .14, .045, 3), (-.40, .62, .14, .048, 1), (.18, .67, .16, .052, 1)]
    if spec.get('sparse', 1.0) > .8:
        pads.append((.46, .62, .11, .045, 1))
    for (fx, fy, rxf, ryf, body) in pads:
        x = (fx + rng.uniform(-.02, .02)) * Wpx
        h = (fy + rng.uniform(-.015, .015)) * H
        rx = rxf * Wpx * rng.uniform(.94, 1.06); ry = ryf * H * rng.uniform(.94, 1.06)
        v = rng.uniform(-.35, .4) * (Wpx / 32.0) * .5 + .08 * (Wpx / 32.0)
        _pad_clump(b, P, x, h, v, rx, ry, leaf_mats(P), s=.135, rz_frac=.56, nscale=460)


def _strand_chain(b, P, x0, h0, length_px, v, rx0, mat_kind, rng, drift=0.0, sway=3.0, segs=5):
    for j in range(segs):
        f = j / max(1, segs - 1)
        x = x0 + drift * f * length_px * .45 + math.sin(f * 5.2 + h0 * .07) * sway
        h = h0 - f * length_px
        rx = rx0 * (1.0 - .28 * f) * rng.uniform(.86, 1.12)
        ry = rx * rng.uniform(1.08, 1.32)
        clump_screen(b, P, x, h, v + rng.uniform(-.04, .04), rx, ry, int(max(44, 230 * (rx / 32.0) ** 2 + 34)),
                     .12 if mat_kind == 'leaf' else .11, leaf_mats(P, mat_kind), rz_frac=.70)


def build_willow(b, P, spec):
    Wpx, Hpx = spec['w'], spec['h']
    H = Hpx - 7
    k2 = Wpx * .965 / 100.0
    rng = random.Random(spec['seed'] + 43)
    lean = spec.get('lean', 0.0)
    strands = int(spec.get('strands', 14))
    crx = .405 * Wpx
    cry = .26 * H
    ccy_h = .67 * H
    # trunk + leaning fork
    foot_m = max(.12, max(4.0, 8.2 * k2) * .70 / 32.0)
    tp_h = [0, .03, .075, .14, .22, .32, .41, .49]
    tp_x = [0, -.3, -1.0, -2.4 + lean * 8, -2.6 + lean * 16, -.6 + lean * 24, .8 + lean * 32, 1.0 + lean * 38]
    prof = [1.15, 1.0, .80, .68, .58, .48, .38, .28]
    limb(b, [pt_s(tp_x[i] * k2, tp_h[i] * H, 0) for i in range(len(tp_h))], [foot_m * p for p in prof], P['bark'], n=10)
    ell_ball(b, pt_s(0, 0, 0), foot_m * 1.25, foot_m * 1.12, foot_m * .32, P['bark'], n=10, rings=4)
    tx, th = tp_x[-1] * k2, tp_h[-1] * H
    # back curtain
    for i in range(max(4, strands // 2)):
        fx = rng.uniform(-.86, .86)
        x0 = fx * crx
        h0 = ccy_h - rng.uniform(.15, .55) * cry - .10 * H
        ln = rng.uniform(.22, .40) * H
        _strand_chain(b, P, x0, h0, ln, -0.35 * (crx / 32.0), rng.uniform(8, 11), 'leaf', rng, drift=fx)
    # crown clouds
    items = [(-.66, .30, .38, .44, 2), (.62, .26, .34, .42, 1), (-.32, .42, .34, .42, 2), (.32, .44, .32, .40, 1),
             (-.80, -.08, .32, .42, 2), (.76, -.14, .30, .38, 1), (-.34, -.36, .38, .44, 3), (.22, -.46, .34, .40, 3),
             (.02, .06, .40, .48, 2), (-.08, -.12, .28, .34, 3)]
    for (fx, fy, rxf, ryf, body) in items:
        x = (fx + rng.uniform(-.03, .03)) * crx
        h = ccy_h - (fy + rng.uniform(-.03, .03)) * cry
        rx = rxf * crx * rng.uniform(.94, 1.06); ry = ryf * cry * rng.uniform(.94, 1.06)
        v = rng.uniform(-.35, .25) * (crx / 32.0) * .5
        _pad_clump(b, P, x, h, v, rx, ry, leaf_mats(P), s=.14, rz_frac=.72)
    # fork limbs
    for side, dxm, dym in ((-1, .20 * Wpx, .17 * H), (1, .21 * Wpx, .18 * H), (0, .02 * Wpx, .22 * H)):
        if side == 0:
            pts = [(tx, th, -.02), (tx + 2.5 * k2, th + dym * .5, -.02), (tx + .5, th + dym, 0)]
        else:
            pts = [(tx + side * .5, th, -.02), (tx + side * dxm * .55, th + dym * .45, -.02), (tx + side * dxm, th + dym, 0)]
        _limb_s(b, pts, [max(.055, foot_m * .45), max(.038, foot_m * .30), .016], P['bark'], n=7)
    # front hanging curtain (in front of trunk and crown)
    for i in range(strands - max(4, strands // 2)):
        fx = rng.uniform(-.90, .90)
        x0 = fx * crx
        h0 = ccy_h + rng.uniform(-.15, .45) * cry
        ln = rng.uniform(.24, .44) * H
        _strand_chain(b, P, x0, h0, ln, .45 * (crx / 32.0) + rng.uniform(0, .15), rng.uniform(9, 12.5), 'leaf', rng, drift=fx * 1.2)
    if spec.get('moss') is not None:
        add_moss(b, P, spec, Wpx, Hpx)


def build_mangrove(b, P, spec):
    Wpx, Hpx = spec['w'], spec['h']
    H = Hpx - 7
    rng = random.Random(spec['seed'] + 47)
    k2 = Wpx * .965 / 100.0
    crx = .5 * .96 * Wpx
    cry = .22 * H
    cch = .60 * H
    foot_m = max(.13, 6.6 * k2 / 32.0)
    # low trunk
    th = .47 * H
    limb(b, [pt_s(0, 0, 0), pt_s(-1.5, th * .35, 0), pt_s(1.0, th * .7, 0), pt_s(-.5, th, 0)],
         [foot_m * 1.25, foot_m * 1.1, foot_m * .86, foot_m * .64], P['bark'], n=9)
    # arching stilt roots around the trunk
    stilt = max(3, int(spec.get('stilt', 4)))
    for i in range(stilt):
        a = i * 2 * math.pi / stilt + rng.uniform(-.2, .2)
        u = math.cos(a); vv = math.sin(a)
        reach_px = rng.uniform(.18, .34) * Wpx * .5 * (1 if u >= 0 else -1)
        depth = vv * (Wpx / 32.0) * .34
        limb(b, [pt_s(.05 * reach_px, th * .85, 0), pt_s(reach_px * .55, th * .52, depth * .6), pt_s(reach_px, 0, depth)],
             [foot_m * .46, foot_m * .30, foot_m * .14], P['bark_dk'] if i % 2 else P['bark'], n=6)
    # flat low crown
    pads = [(-.62, -.05, .36, .22), (-.28, -.36, .34, .24), (.18, -.42, .36, .24), (.62, -.08, .34, .22),
            (.0, .10, .36, .22), (-.52, .34, .30, .18), (.48, .36, .30, .18)]
    for (fx, fy, rxf, ryf) in pads:
        x = (fx + rng.uniform(-.03, .03)) * crx
        h = cch - (fy + rng.uniform(-.03, .03)) * cry
        rx = rxf * crx * rng.uniform(.94, 1.06); ry = ryf * cry * rng.uniform(.94, 1.06)
        v = rng.uniform(-.4, .35) * (crx / 32.0) * .45
        _pad_clump(b, P, x, h, v, rx, ry, leaf_mats(P), s=.135, rz_frac=.68)
    # a few thin aerial roots hanging from the crown
    for i in range(max(2, int(spec.get('aerial', 2)))):
        x = rng.uniform(-.55, .55) * crx
        h0 = cch - rng.uniform(.05, .2) * cry
        h1 = max(.16 * H, h0 - rng.uniform(.16, .30) * H)
        v = rng.uniform(-.1, .35) * (crx / 32.0) * .4
        limb(b, [pt_s(x, h0, v), pt_s(x + rng.uniform(-2, 2), (h0 + h1) * .5, v), pt_s(x + rng.uniform(-2, 2), h1, v)],
             [.022, .016, .012], P['bark_dk'], n=5)


def build_dead_tree(b, P, spec):
    Wpx, Hpx = spec['w'], spec['h']
    H = Hpx - 7
    rng = random.Random(spec['seed'] + 53)
    style = spec.get('style', 'snag')
    snow = spec.get('snow') is not None
    k2 = Wpx * .965 / 100.0
    foot_m = max(.09, max(3.4, 6.4 * k2) * .62 / 32.0)
    drift = (style == 'driftwood')
    # main trunk, leaning and twisted
    top_h = (.52 if not drift else .58) * H
    leanx = (rng.uniform(-.08, .08) if not drift else rng.uniform(.14, .24)) * Wpx
    pts = [(0, 0, 0), (-.02 * Wpx, top_h * .22, 0), (.05 * Wpx, top_h * .48, .02), (.01 * Wpx + leanx * .5, top_h * .75, 0),
           (leanx, top_h, 0)]
    prof = [1.15, 1.0, .78, .58, .38]
    _limb_s(b, pts, [foot_m * p for p in prof], P['bark'], n=9)
    ell_ball(b, pt_s(0, 0, 0), foot_m * 1.25, foot_m * 1.15, foot_m * .30, P['bark'], n=9, rings=4)
    tips = []
    # primary broken limbs
    nlimbs = 4 if not drift else 5
    for i in range(nlimbs):
        side = -1 if i % 2 == 0 else 1
        start_h = top_h * rng.uniform(.42, .96)
        start_x = leanx * (start_h / top_h) + rng.uniform(-3, 3)
        dx = side * rng.uniform(.22, .42) * Wpx
        up = (rng.uniform(.14, .28) if not drift else rng.uniform(.20, .32)) * H
        r0 = foot_m * rng.uniform(.42, .62)
        midx = start_x + dx * .45; midh = start_h + up * .62
        ex = start_x + dx; eh = start_h + up
        limb(b, [pt_s(start_x, start_h, 0), pt_s(midx, midh, .03 * side), pt_s(ex, eh, 0)], [r0, r0 * .62, r0 * .22],
             P['bark'] if i % 2 else P['bark_dk'], n=7)
        tips.append((ex, eh, r0 * .25))
        # secondary and tertiary twigs
        for j in range(rng.randint(2, 3)):
            s2 = rng.choice((-1, 1))
            dx2 = s2 * rng.uniform(.09, .22) * Wpx
            up2 = rng.uniform(.06, .17) * H
            bx = midx + dx * rng.uniform(.10, .40); bh = midh - up * rng.uniform(-.05, .18)
            tx2 = bx + dx2; th2 = bh + up2
            limb(b, [pt_s(bx, bh, 0), pt_s(bx + dx2 * .5, bh + up2 * .56, 0), pt_s(tx2, th2, 0)],
                 [r0 * .42, r0 * .24, .011], P['bark_dk'], n=6)
            tips.append((tx2, th2, r0 * .18))
            # tertiary fork
            if rng.random() < .65:
                dx3 = rng.choice((-1, 1)) * rng.uniform(.05, .12) * Wpx
                up3 = rng.uniform(.04, .10) * H
                limb(b, [pt_s(bx + dx2 * .45, bh + up2 * .5, 0), pt_s(bx + dx2 * .45 + dx3, bh + up2 * .5 + up3, 0)],
                     [r0 * .22, .009], P['bark_dk'], n=5)
                tips.append((bx + dx2 * .45 + dx3, bh + up2 * .5 + up3, .01))
    # a crown leader snapping upward (not for driftwood)
    if not drift:
        limb(b, [pt_s(leanx * .9, top_h * .86, 0), pt_s(leanx + rng.uniform(-.05, .05) * Wpx, (top_h + H) * .62, 0),
                 pt_s(leanx + rng.uniform(-.08, .08) * Wpx, H * .94, 0)],
             [foot_m * .52, foot_m * .30, .012], P['bark'], n=7)
    if snow:
        for (x, h, r) in rng.sample(tips, min(3, len(tips))):
            clump_screen(b, P, x - 1.5, h + 2.5, 0, max(8.5, abs(x) * .14 + 8.5), 5.4, 78, .125, leaf_mats(P, 'snow'), rz_frac=.45)
    if spec.get('moss') is not None:
        add_moss(b, P, spec, Wpx, Hpx)


def _spiky_rosette(b, P, cx, ch, v, radius_m, rng, n=16):
    mats = ['leaf', 'leaf_lt', 'leaf', 'leaf_dk', 'leaf']
    base = pt_s(cx, ch, v)
    for i in range(n):
        a = i * 2.39996 + rng.uniform(-.25, .25)
        up = rng.uniform(-.15, 1.0)
        horiz = math.sqrt(max(.05, 1 - up * up))
        d = lw(math.cos(a) * horiz, math.sin(a) * horiz * .6, up)
        d = d.normalized() * radius_m * rng.uniform(.72, 1.08)
        leaf_quad(b, base + lw(0, 0, -0.05), base + d, .12, P[mats[i % len(mats)]], fold=.10)
    clump_screen(b, P, cx, ch, v, radius_m * 32 * .55, radius_m * ZPX * .46, 90, .105, leaf_mats(P), rz_frac=.8)


def build_joshua(b, P, spec):
    Wpx, Hpx = spec['w'], spec['h']
    H = Hpx - 7
    rng = random.Random(spec['seed'] + 59)
    arms = int(spec.get('arms', 2))
    k2 = Wpx * .965 / 100.0
    foot_m = max(.10, 6.8 * k2 / 32.0)
    stem_h = H * (spec.get('height', .86) * .52)
    # thick shaggy trunk
    pts = [(0, 0, 0), (-2 * k2, stem_h * .3, 0), (2 * k2, stem_h * .62, 0), (-1 * k2, stem_h, 0)]
    _limb_s(b, pts, [foot_m * 1.35, foot_m * 1.15, foot_m * .95, foot_m * .76], P['bark'], n=9)
    ell_ball(b, pt_s(0, 0, 0), foot_m * 1.35, foot_m * 1.2, foot_m * .30, P['bark'], n=9, rings=4)
    tips = [(pts[-1][0], stem_h, 0.0)]
    for i in range(arms):
        side = -1 if i % 2 == 0 else 1
        sx = pts[-1][0] + side * rng.uniform(.10, .20) * Wpx
        sh = stem_h + rng.uniform(.22, .36) * H
        limb(b, [pt_s(pts[-1][0], stem_h * .92, 0), pt_s((pts[-1][0] + sx) * .5, (stem_h + sh) * .5 + 4, 0), pt_s(sx, sh, 0)],
             [foot_m * .58, foot_m * .44, foot_m * .30], P['bark'], n=8)
        tips.append((sx, sh, 0.0))
    for (tx, th, tv) in tips:
        rad = .38 + .12 * rng.random()
        _spiky_rosette(b, P, tx, th, tv, rad, rng, n=20)


def _ribbon_leaf(b, P, pts, max_w, mat):
    """curved solid leaf ribbon along 3D points with a sine width profile."""
    n = len(pts)
    for i in range(n - 1):
        f0 = i / (n - 1); f1 = (i + 1) / (n - 1)
        w0 = max_w * (math.sin(math.pi * min(1.0, f0 * .95 + .04)) ** .55)
        w1 = max_w * (math.sin(math.pi * min(1.0, f1 * .95 + .04)) ** .55)
        p0, p1 = Vector(pts[i]), Vector(pts[i + 1])
        d = p1 - p0
        if d.length < 1e-5:
            continue
        side = Vector((d.y, -d.x, 0))
        if side.length < 1e-4:
            side = Vector((1, 0, 0))
        side.normalize()
        nrm = side.cross(d).normalized()
        fold0 = nrm * (w0 * .18); fold1 = nrm * (w1 * .18)
        a0 = p0 - side * w0; b0 = p0 + fold0; c0 = p0 + side * w0
        a1 = p1 - side * w1; b1 = p1 + fold1; c1 = p1 + side * w1
        b.face([a0, b0, b1, a1], mat)
        b.face([b0, c0, c1, b1], mat)


def build_banana(b, P, spec):
    Wpx, Hpx = spec['w'], spec['h']
    H = Hpx - 7
    rng = random.Random(spec['seed'] + 61)
    k2 = Wpx * .965 / 100.0
    nleaves = int(spec.get('leaves', 5))
    stem_h = H * min(.55, max(.22, spec.get('trunk_h', .36) * 1.05))
    stem_r = max(.06, 5.2 * k2 / 32.0)
    limb(b, [pt_s(0, 0, 0), pt_s(1.5 * k2, stem_h * .35, 0), pt_s(-1.0 * k2, stem_h * .7, 0), pt_s(.5 * k2, stem_h, 0)],
         [stem_r * 1.25, stem_r * 1.05, stem_r * .86, stem_r * .60], P['bark'], n=9)
    ell_ball(b, pt_s(0, 0, 0), stem_r * 2.2, stem_r * 1.9, stem_r * .6, P['bark'], n=9, rings=4)
    crown = pt_s(.5 * k2, stem_h, 0)
    mats = ['leaf', 'leaf_lt', 'leaf', 'leaf_dk', 'leaf', 'leaf_lt']
    for i in range(nleaves):
        ang = i * 2 * math.pi / max(1, nleaves) + rng.uniform(-.25, .25) + .5
        ca, sa = math.cos(ang), math.sin(ang)
        d = Vector((ca, sa, 0)); side = Vector((-sa, ca, 0))
        L = (.30 + .12 * rng.random()) * Wpx / 32.0 + .55
        lift = L * rng.uniform(.34, .52)
        drop = L * rng.uniform(.42, .68)
        pts = []
        for j in range(8):
            t = j / 7
            pts.append(crown + d * (L * t) + Vector((0, 0, lift * math.sin(math.pi * t) - drop * (t ** 1.7))))
        # drooping midrib stem
        limb(b, pts, [.05, .048, .044, .038, .032, .025, .017, .009], 'leaf_stem', n=5)
        _ribbon_leaf(b, P, pts, .34 + .10 * rng.random(), P[mats[i % len(mats)]])
    # one upright young leaf spear
    up_pts = [crown, crown + Vector((rng.uniform(-.1, .1), 0.02, H * .08 / ZPX)),
              crown + Vector((rng.uniform(-.18, .18), 0.04, H * .17 / ZPX))]
    _ribbon_leaf(b, P, up_pts, .14, P['leaf_lt'])


def build_tree(b, P, spec):
    fn = spec['fn']
    if fn == 'conifer':
        return build_conifer_layout(b, P, spec)
    if fn == 'palm':
        return build_palm(b, P, spec)
    if fn == 'broadleaf':
        return build_broadleaf_layout(b, P, spec)
    if fn == 'pad_pine':
        return build_pad_pine(b, P, spec)
    if fn == 'wind_tree':
        return build_wind_tree(b, P, spec)
    if fn == 'acacia':
        return build_acacia(b, P, spec)
    if fn == 'baobab':
        return build_baobab(b, P, spec)
    if fn == 'willow':
        return build_willow(b, P, spec)
    if fn == 'mangrove':
        return build_mangrove(b, P, spec)
    if fn == 'dead_tree':
        return build_dead_tree(b, P, spec)
    if fn == 'joshua':
        return build_joshua(b, P, spec)
    if fn == 'banana':
        return build_banana(b, P, spec)
    if fn == 'rainforest_giant':
        return build_broadleaf_layout(b, P, spec)
    raise ValueError('unknown tree archetype: ' + fn)
