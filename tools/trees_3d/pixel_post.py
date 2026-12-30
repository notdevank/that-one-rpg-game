import json, sys, random, math, os, numpy as np
from PIL import Image
from scipy import ndimage as ndi
HERE=os.path.dirname(os.path.abspath(__file__))
SPECS={s['id']:s for s in json.load(open(os.path.join(HERE,'tree_specs.json'),encoding='utf-8'))['trees']}
INK=(40,28,13); SH_RGB=(12,18,28); SH_ALPHAS=(104,68,38)
W=H=384; BASE_X=192; BASE_Y=287

def srgb(x):
    x=np.clip(x,0,1)
    return np.where(x<=.0031308, 12.92*x, 1.055*x**(1/2.4)-.055)

def tone_ramp(tones): return np.array(tones,np.uint8)

def make_ramps(spec):
    r=spec['ramp']; snow=spec.get('snow') or [[150,166,192],[186,202,228],[218,230,246],[242,247,255],[255,255,255]]
    moss=spec.get('moss') or r; grass=spec.get('grass') or r
    accent=spec.get('accent') or [255,200,80]
    accent_ramp=[[int(c*.55) for c in accent],[int(c*.75) for c in accent],list(accent),[min(255,int(c*1.15+20)) for c in accent],[min(255,int(c*1.3+45)) for c in accent]]
    return dict(leaf=tone_ramp(r), grass=tone_ramp(grass), snow=tone_ramp(snow), moss=tone_ramp(moss), accent=tone_ramp(accent_ramp), bark=tone_ramp(spec['bark']))

def ramp_group(name):
    if name.startswith('wood_'): return 'bark'
    if name.startswith(('leaf_grass','grass')): return 'grass'
    if name.startswith('snow'): return 'snow'
    if name.startswith('moss'): return 'moss'
    if name.startswith(('petal_accent','flower_')): return 'accent'
    if name.startswith(('leaf','core','cherry','blade')): return 'leaf'
    return None

def render_to_pixels(z, spec, ramps):
    ex=2**float(z['exposure'])
    C=np.stack([z['Combined_R'],z['Combined_G'],z['Combined_B']],-1).astype(np.float64)
    C=np.nan_to_num(C*ex,nan=0,posinf=4,neginf=0)
    A=z['Combined_A'].astype(np.float64)
    op=A>.5
    rgb=(srgb(C)*255+.5).astype(np.uint8)
    lums=rgb.astype(np.float32)@np.array([.2126,.7152,.0722],np.float32)
    names=json.loads(str(z['names'])); matmap={int(k):v for k,v in names['mat'].items()}
    mid=np.rint(z['MaterialIndex_X']).astype(int)
    out=np.zeros((*op.shape,4),np.uint8); out[op,:3]=rgb[op]; out[op,3]=255
    # smooth luminance inside opaque area for coherent bands
    w=op.astype(np.float64)
    num=ndi.gaussian_filter(lums*w,.85); den=ndi.gaussian_filter(w,.85)
    ls=np.where(den>.15, num/np.maximum(den,1e-6), lums)
    groups={}
    for mi,name in matmap.items():
        g=ramp_group(name)
        if g: groups.setdefault(g,[]).append(mi)
    # depth for occlusion seams (depth: smaller = nearer)
    dep=np.where(op,z['Depth_Z'].astype(np.float64),1e4)
    seam=np.zeros_like(op)
    for dy,dx in ((0,1),(1,0),(0,-1),(-1,0)):
        dn=np.roll(np.roll(dep,dy,0),dx,1)
        on=np.roll(np.roll(op,dy,0),dx,1)
        seam |= op & on & (dn < dep - .18)
    for g,mids in groups.items():
        mask=op & np.isin(mid,mids)
        if not mask.any(): continue
        ramp=ramps[g]; vals=ls[mask]
        QS={'leaf':[.08,.25,.56,.85],'bark':[.14,.36,.68,.90],'grass':[.10,.30,.60,.86],'snow':[.06,.22,.54,.84],'moss':[.09,.27,.58,.86],'accent':[.10,.30,.60,.86]}
        qs=np.quantile(vals,QS.get(g,[.09,.26,.56,.84]))
        idx=np.zeros(mid.shape,dtype=np.int32)
        idx[mask]=np.searchsorted(qs,ls[mask],side='right')
        if g in ('leaf','bark','grass'):
            idx=np.where(mask & seam & (idx>0), idx-1, idx)
        for qi in range(5):
            mm=mask & (idx==qi); out[mm,:3]=ramp[qi]
    return out, mid, op

def put(arr,x,y,col,only_opaque=False):
    if 0<=y<arr.shape[0] and 0<=x<arr.shape[1]:
        if only_opaque and arr[y,x,3]==0: return
        arr[y,x,:3]=col; arr[y,x,3]=255

def draw_grass(arr, spec, ramps, rng, art_h, base_x=BASE_X, base_y=BASE_Y, tufts=5):
    ramp=ramps['grass']; deep,sh,mid,li,hi=[tuple(int(v) for v in c) for c in ramp]
    gh=spec.get('grass_h',6.2); scale=gh/6.2
    halfw=max(12, int(art_h*0.17)); ncl=int(min(6, max(3, tufts)))
    cols=[deep,sh,mid,li,hi]
    def blade(bx,by,h,lean,thick,tone_i):
        for t in np.linspace(0,1,max(2,int(h*2.2))):
            cx=bx+lean*(t**1.35); cy=by-h*t
            w=thick*(1-.72*t)
            x0=int(round(cx-w/2)); x1=int(round(cx+w/2))
            for x in range(x0,x1+1):
                if x==x0: col=cols[min(4,tone_i+1)] if w>1.2 else cols[tone_i]
                elif x==x1: col=cols[max(0,tone_i-1)]
                else: col=cols[tone_i]
                put(arr,x,int(round(cy)),col)
    for i in range(ncl):
        side=-1 if i%2 else 1
        tx=base_x+int(side*rng.uniform(halfw*.28,halfw)); ty=base_y+rng.randint(-1,1)
        nb=rng.randint(5,8); height=(5.5+2.6*rng.random())*scale*(1.05 if i%2 else .85)
        for b in range(nb):
            off=rng.uniform(-5,5); bh=height*rng.uniform(.65,1.15)
            lean=rng.uniform(-2.6,2.6)+side*.5; thick=1.7+rng.random()*.7
            ti=rng.choice([2,2,3,3,4,1])
            blade(tx+off,ty+rng.randint(0,1),bh,lean,thick,ti)
    for k in range(spec.get('fallen',1)):
        side=rng.choice((-1,1)); lx=base_x+int(side*rng.uniform(halfw*.35,halfw*1.05)); ly=base_y-rng.randint(0,2)
        c=li if rng.random()<.5 else mid
        put(arr,lx,ly,c); put(arr,lx+1,ly,c); put(arr,lx+1,ly-1,li if c==mid else hi)

def bark_detail(arr, bark_mask, ramps, rng, amount=1.0):
    ramp=ramps['bark']; deep,sh,mid,li,hi=[tuple(int(v) for v in c) for c in ramp]
    ys,xs=np.where(bark_mask)
    if len(ys)<20: return
    y0,y1=ys.min(),ys.max(); rowcounts=bark_mask.sum(1); maxw=rowcounts.max()
    rows=np.where((rowcounts>0)&(rowcounts<max(18,maxw*.72)))[0]
    if len(rows)<8: rows=np.arange(y0,y1+1)
    ty0,ty1=rows.min(),rows.max()
    for k in range(int(5*amount)):
        y=rng.randint(ty0,max(ty0,ty1-int((ty1-ty0)*.35)))
        xr=np.where(bark_mask[y])[0]
        if len(xr)<5: continue
        x=int(rng.choice(xr[2:-2])); ln=rng.randint(3,7)
        for j in range(ln):
            yy=y+j
            if yy<=ty1 and bark_mask[yy,x]:
                put(arr,x,yy,deep if j%3 else sh,only_opaque=True)
        if x+2<W and bark_mask[min(ty1,y+2),x+2]:
            for j in range(2,5):
                yy=y+1+j
                if yy<=ty1 and bark_mask[yy,x+2]:
                    put(arr,x+2,yy,hi if j==2 else li,only_opaque=True)

def finish_sprite(arr, ink=INK):
    op=arr[...,3]>0
    ring=np.zeros_like(op)
    ring[1:,:]|=op[:-1,:]; ring[:-1,:]|=op[1:,:]; ring[:,1:]|=op[:,:-1]; ring[:,:-1]|=op[:,1:]
    ring &= ~op
    arr2=arr.copy(); arr2[ring,:3]=ink; arr2[ring,3]=255
    bg=arr2[...,3]==0; arr2[bg]=0
    ys,xs=np.where(arr2[...,3]>0)
    if len(xs)==0: raise RuntimeError('empty sprite')
    left,right,top,bottom=xs.min(),xs.max(),ys.min(),ys.max()
    base=bottom
    low=arr2[...,3][max(0,base-2):base+1,:]>0
    _,lx=np.where(low); bcx=float(lx.mean()) if len(lx) else (left+right)/2
    artw=right-left+1; srx=max(5.0,artw*.38); sry=3.0; scy=base+1.0
    yy,xx=np.mgrid[0:H,0:W]
    d2=((xx-bcx)/srx)**2+((yy-scy)/sry)**2
    sh=np.where(d2<=.34,SH_ALPHAS[0],np.where(d2<=.68,SH_ALPHAS[1],np.where(d2<=1.0,SH_ALPHAS[2],0))).astype(np.uint8)
    sh[arr2[...,3]>0]=0
    sy,sx=np.where(sh>0)
    if len(sx):
        l=min(left,int(sx.min())); r=max(right,int(sx.max())); b=max(int(ys.max()),int(sy.max()))
    else: l,r,b=left,right,bottom
    l=max(0,l-1); r=min(W-1,r+1); t=max(0,top-1); b=min(H-1,b+1)
    out=np.zeros((b-t+1,r-l+1,4),np.uint8)
    sub=arr2[t:b+1,l:r+1]; opm=sub[...,3]>0
    out[opm,:3]=sub[opm,:3]; out[opm,3]=255
    sub_sh=sh[t:b+1,l:r+1]>0; only=sub_sh & ~opm
    out[only,:3]=SH_RGB; out[only,3]=sh[t:b+1,l:r+1][only]
    return Image.fromarray(out), dict(width=out.shape[1],height=out.shape[0],base_offset_y=int(b-base))

def qa_sprite(im, meta, spec):
    errs = []
    w, h = im.size
    if not (50 <= w <= 290 and 64 <= h <= 232):
        errs.append(f"tree size {w}x{h} out of range")
    arr = im.convert("RGBA").tobytes()
    opaque = soft = bad = 0
    for i in range(0, len(arr), 4):
        a = arr[i + 3]
        if a == 255: opaque += 1
        elif a > 0:
            soft += 1
            if (arr[i], arr[i + 1], arr[i + 2]) != (12, 18, 28): bad += 1
    if opaque < 120: errs.append(f"too few opaque pixels ({opaque})")
    if soft == 0: errs.append("missing soft shadow")
    if bad: errs.append(f"{bad} halo pixels")
    bo = meta["base_offset_y"]
    if bo < 2: errs.append(f"base_offset_y {bo} < 2")
    if not any(arr[(h - bo - 1) * w * 4 + x * 4 + 3] == 255 for x in range(w)):
        errs.append("empty contact row")
    def op_at(x, y): return arr[(y * w + x) * 4 + 3] == 255
    if (any(op_at(x, 0) for x in range(w)) or any(op_at(x, h - 1) for x in range(w)) or
            any(op_at(0, y) for y in range(h)) or any(op_at(w - 1, y) for y in range(h))):
        errs.append("opaque art clipped at sprite edge")
    for y in range(h - bo, h):
        if any(arr[(y * w + x) * 4 + 3] == 255 for x in range(w)):
            errs.append("opaque art below base line"); break
    # detached tiny foliage specks above the ground dressing
    seen = [[False] * w for _ in range(h)]
    comps = []
    for y0 in range(h):
        for x0 in range(w):
            if not op_at(x0, y0) or seen[y0][x0]: continue
            stack = [(y0, x0)]; seen[y0][x0] = True; pts = []
            while stack:
                cy, cx = stack.pop(); pts.append((cy, cx))
                for dy in (-1, 0, 1):
                    for dx in (-1, 0, 1):
                        qy, qx = cy + dy, cx + dx
                        if 0 <= qy < h and 0 <= qx < w and op_at(qx, qy) and not seen[qy][qx]:
                            seen[qy][qx] = True; stack.append((qy, qx))
            comps.append(pts)
    base_row = h - bo - 1
    comps.sort(key=len, reverse=True)
    for pts in comps[1:]:
        if len(pts) <= 180 and max(p_[0] for p_ in pts) <= base_row - 8:
            errs.append(f"detached {len(pts)} px foliage speck above the ground"); break
    # target height tolerance (V6 class size)
    if abs(h - spec['h']) > max(4.0, spec['h'] * .035):
        errs.append(f"height {h} misses frozen V6 target {spec['h']}")
    return errs


def drop_specks(arr, base_y, max_px=220):
    """remove tiny detached leaf scraps floating above the ground dressing."""
    op = arr[..., 3] > 0
    lab, n = ndi.label(op, structure=np.ones((3, 3), int))
    if n <= 1:
        return
    sizes = np.bincount(lab.ravel())
    for lb in range(1, n + 1):
        if sizes[lb] > max_px:
            continue
        ys, xs = np.where(lab == lb)
        if len(ys) and ys.max() <= base_y - 8:
            arr[ys, xs] = 0


def process(tid, base, out_path=None, verbose=True):
    spec = SPECS[tid]
    z = np.load(base + '.npz'); ramps = make_ramps(spec)
    arr, mid, op = render_to_pixels(z, spec, ramps)
    names = json.loads(str(z['names'])); matmap = {int(k): v for k, v in names['mat'].items()}
    bark_mask = np.isin(mid, [i for i, n in matmap.items() if n.startswith('wood_')]) & op
    rng = random.Random(spec['seed'] + 5)
    hpx = int(spec['h'])
    bys, bxs = np.where(bark_mask)
    if len(bys):
        base_y = int(bys.max())
        low = bark_mask[max(0, base_y - 2):base_y + 1, :]
        _, lx = np.where(low)
        base_x = int(round(lx.mean())) if len(lx) else BASE_X
    else:
        base_x, base_y = BASE_X, BASE_Y
    # fewer ground tufts for conifers / dry trees, still present
    gn = spec.get('grass_n', 5 if spec['fn'] in ('broadleaf', 'willow', 'rainforest_giant') else 3)
    drop_specks(arr, base_y)
    draw_grass(arr, spec, ramps, rng, max(60, hpx - 4), base_x=base_x, base_y=base_y, tufts=gn)
    bark_detail(arr, bark_mask, ramps, rng, amount=1.0)
    im, meta = finish_sprite(arr)
    meta['colors'] = int(len(np.unique(np.asarray(im).reshape(-1, 4), axis=0)))
    meta['errors'] = qa_sprite(im, meta, spec)
    meta['id'] = tid
    out_path = out_path or os.path.join(os.path.dirname(base), tid + '_final.png')
    os.makedirs(os.path.dirname(out_path), exist_ok=True)
    im.save(out_path, format='PNG')
    if verbose:
        print(tid, {k: v for k, v in meta.items() if k != 'errors'}, 'QA', 'ok' if not meta['errors'] else meta['errors'])
    return im, meta


def main():
    import argparse
    ap = argparse.ArgumentParser()
    ap.add_argument('--passes', required=True)
    ap.add_argument('--out', required=True)
    ap.add_argument('--ids', default='all')
    ap.add_argument('--meta', default='')
    A = ap.parse_args()
    ids = list(SPECS) if A.ids == 'all' else [x for x in A.ids.split(',') if x]
    metas = {}
    for tid in ids:
        base = os.path.join(A.passes, tid)
        if not os.path.exists(base + '.npz'):
            print('skip (no passes):', tid); continue
        out_path = os.path.join(A.out, SPECS[tid]['biome'].lower(), tid + '.png')
        _im, meta = process(tid, base, out_path)
        metas[tid] = meta
    if A.meta:
        with open(A.meta, 'w', encoding='utf-8') as f:
            json.dump(metas, f, indent=1)
    bad = {k: v['errors'] for k, v in metas.items() if v['errors']}
    print(f'processed {len(metas)} trees, {len(bad)} with QA notes')
    for k, v in list(bad.items())[:20]:
        print('  -', k, v)


if __name__ == '__main__':
    main()
