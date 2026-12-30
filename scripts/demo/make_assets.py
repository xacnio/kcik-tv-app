#!/usr/bin/env python3
"""Make invented pictures and a short test stream for KCIKTV demo screenshots.

Everything is drawn from code with fixed random seeds: no real people, no game
art, no logos and no text except category names and avatar monograms.

    python scripts/demo/make_assets.py

Needs Pillow and ffmpeg (CPU only: libx264). Output: scripts/demo/out/
"""

import math
import os
import random
import shutil
import subprocess
import sys
import time

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

ROOT = os.path.dirname(os.path.abspath(__file__))
OUT = ROOT + '/out'
FFMPEG = 'C:/ffmpeg-4.4-full_build/bin/ffmpeg.exe'
FONT = 'C:/Windows/Fonts/segoeuib.ttf'
if not os.path.exists(FONT):
    FONT = 'C:/Windows/Fonts/arialbd.ttf'

LANCZOS = Image.Resampling.LANCZOS
BILINEAR = Image.Resampling.BILINEAR
BICUBIC = Image.Resampling.BICUBIC


# ---------------------------------------------------------------- colour --

def C(c):
    if isinstance(c, str):
        return tuple(int(c[i:i + 2], 16) for i in (1, 3, 5))
    return tuple(c)


def mix(a, b, t):
    a, b = C(a), C(b)
    return tuple(int(round(x + (y - x) * t)) for x, y in zip(a, b))


def ramp(stops, t):
    if t <= stops[0][0]:
        return C(stops[0][1])
    for (p0, c0), (p1, c1) in zip(stops, stops[1:]):
        if t <= p1:
            return mix(c0, c1, (t - p0) / (p1 - p0) if p1 > p0 else 1.0)
    return C(stops[-1][1])


def rgba(c, a):
    return C(c) + (int(max(0, min(255, a))),)


def clamp(v, lo=0.0, hi=1.0):
    return lo if v < lo else hi if v > hi else v


def smooth(t):
    t = clamp(t)
    return t * t * (3 - 2 * t)


# ------------------------------------------------------------ gradients --

def vg(w, h, stops):
    """Vertical gradient; stop positions are fractions of h."""
    col = Image.new('RGB', (1, h))
    col.putdata([ramp(stops, (y + 0.5) / h) for y in range(h)])
    return col.resize((w, h), Image.Resampling.NEAREST)


def hg(w, h, stops):
    row = Image.new('RGB', (w, 1))
    row.putdata([ramp(stops, (x + 0.5) / w) for x in range(w)])
    return row.resize((w, h), Image.Resampling.NEAREST)


def vmask(w, h, stops):
    """Vertical L mask; stops are (fraction of h, 0..1)."""
    col = Image.new('L', (1, h))
    vals = []
    for y in range(h):
        t = (y + 0.5) / h
        v = stops[-1][1]
        if t <= stops[0][0]:
            v = stops[0][1]
        else:
            for (p0, a), (p1, b) in zip(stops, stops[1:]):
                if t <= p1:
                    v = a + (b - a) * ((t - p0) / (p1 - p0) if p1 > p0 else 1)
                    break
        vals.append(int(255 * clamp(v)))
    col.putdata(vals)
    return col.resize((w, h), Image.Resampling.NEAREST)


def _make_rad():
    n = 256
    data = []
    for y in range(n):
        for x in range(n):
            d = math.hypot(x - 127.5, y - 127.5) / 128.0
            data.append(int(255 * max(0.0, 1.0 - d)))
    m = Image.new('L', (n, n))
    m.putdata(data)
    return m


RAD = _make_rad()


def glow(img, cx, cy, rx, color, alpha=1.0, ry=None, gamma=2.0, mode='screen'):
    ry = ry or rx
    w, h = max(2, int(2 * rx)), max(2, int(2 * ry))
    m = RAD.point(lambda v: int(255 * alpha * (v / 255.0) ** gamma)).resize((w, h), BILINEAR)
    x0, y0 = int(round(cx - w / 2)), int(round(cy - h / 2))
    region = img.crop((x0, y0, x0 + w, y0 + h))
    col = Image.new('RGB', (w, h), C(color))
    src = ImageChops.screen(region, col) if mode == 'screen' else col
    region.paste(src, (0, 0), m)
    img.paste(region, (x0, y0))


def mask_of(size, fn, blur=0):
    m = Image.new('L', size, 0)
    fn(ImageDraw.Draw(m))
    if blur:
        m = m.filter(ImageFilter.GaussianBlur(blur))
    return m


def scale_mask(m, alpha):
    if alpha >= 0.999:
        return m
    return m.point(lambda v: int(v * alpha))


def paint(img, mask, src, alpha=1.0, mode='normal'):
    """Blend a colour or image into img through mask."""
    mask = scale_mask(mask, alpha)
    if mode == 'screen':
        layer = src if isinstance(src, Image.Image) else Image.new('RGB', img.size, C(src))
        src = ImageChops.screen(img, layer)
    if isinstance(src, Image.Image):
        img.paste(src, (0, 0), mask)
    else:
        img.paste(C(src), (0, 0) + img.size, mask)


def poly_mask(size, pts, blur=0):
    return mask_of(size, lambda d: d.polygon([tuple(p) for p in pts], fill=255), blur)


def fill_poly(img, pts, src, alpha=1.0, blur=0, mode='normal'):
    paint(img, poly_mask(img.size, pts, blur), src, alpha, mode)


def band(img, y0, y1, color, peak=0.5, a_top=0.0, a_bot=0.0, mode='normal'):
    """Soft horizontal band: alpha a_top at y0, peak in the middle, a_bot at y1."""
    W, H = img.size
    m = vmask(W, H, [(0, 0), (y0 / H - 1e-4, 0), (y0 / H, a_top), ((y0 + y1) / 2 / H, peak), (y1 / H, a_bot),
                     (y1 / H + 1e-4, 0), (1, 0)])
    paint(img, m, color, 1.0, mode)


def vignette(img, strength=0.28):
    W, H = img.size
    small = Image.new('L', (64, 36))
    vals = []
    for y in range(36):
        for x in range(64):
            dx, dy = (x + 0.5) / 32 - 1, (y + 0.5) / 18 - 1
            d = (dx * dx * 0.8 + dy * dy) / 1.8
            vals.append(int(255 * (1 - strength * smooth(d * 1.2))))
    small.putdata(vals)
    v = small.resize((W, H), BICUBIC)
    return ImageChops.multiply(img, Image.merge('RGB', (v, v, v)))


# ----------------------------------------------------------- geometry --

def mpd(rng, n_pow=8, rough=0.55):
    """1D midpoint displacement, values normalised to 0..1."""
    n = 2 ** n_pow + 1
    a = [0.0] * n
    a[0], a[-1] = rng.uniform(-1, 1), rng.uniform(-1, 1)
    step, s = n - 1, 1.0
    while step > 1:
        half = step // 2
        for i in range(half, n - 1, step):
            a[i] = (a[i - half] + a[i + half]) / 2 + rng.uniform(-1, 1) * s
        s *= rough
        step = half
    lo, hi = min(a), max(a)
    return [(v - lo) / (hi - lo or 1) for v in a]


def ridge(rng, W, base_fn, amp, n_pow=8, rough=0.55):
    vals = mpd(rng, n_pow, rough)
    n = len(vals)
    return [(W * i / (n - 1), base_fn(i / (n - 1)) - amp * vals[i]) for i in range(n)]


def jag_line(rng, p0, p1, depth=5, amt=10.0, rough=0.55):
    pts = [p0, p1]
    s = amt
    for _ in range(depth):
        new = [pts[0]]
        for a, b in zip(pts, pts[1:]):
            mx, my = (a[0] + b[0]) / 2, (a[1] + b[1]) / 2
            dx, dy = b[0] - a[0], b[1] - a[1]
            L = math.hypot(dx, dy) or 1
            o = rng.uniform(-1, 1) * s
            new += [(mx - dy / L * o, my + dx / L * o), b]
        pts = new
        s *= rough
    return pts


def jag_poly(rng, pts, depth=3, amt=6.0):
    out = []
    for a, b in zip(pts, pts[1:] + pts[:1]):
        seg = jag_line(rng, a, b, depth, amt)
        out += seg[:-1]
    return out


def ellipse_poly(cx, cy, rx, ry, angle=0.0, n=48):
    ca, sa = math.cos(angle), math.sin(angle)
    pts = []
    for i in range(n):
        t = 2 * math.pi * i / n
        x, y = rx * math.cos(t), ry * math.sin(t)
        pts.append((cx + x * ca - y * sa, cy + x * sa + y * ca))
    return pts


def leaf_poly(x, y, length, width, angle, n=20):
    """Leaf from (x, y) pointing along angle (radians, 0 = right)."""
    ca, sa = math.cos(angle), math.sin(angle)
    pts = []
    for i in range(n + 1):
        t = i / n
        pts.append((t * length, math.sin(math.pi * t) * width / 2))
    for i in range(n, -1, -1):
        t = i / n
        pts.append((t * length, -math.sin(math.pi * t) * width / 2))
    return [(x + px * ca - py * sa, y + px * sa + py * ca) for px, py in pts]


def heart_poly(cx, cy, size, n=80):
    pts = []
    for i in range(n):
        t = 2 * math.pi * i / n
        x = 16 * math.sin(t) ** 3
        y = 13 * math.cos(t) - 5 * math.cos(2 * t) - 2 * math.cos(3 * t) - math.cos(4 * t)
        pts.append((cx + x * size / 32, cy - y * size / 32))
    return pts


def star_poly(cx, cy, r_out, r_in, n=5, rot=-math.pi / 2):
    pts = []
    for i in range(2 * n):
        r = r_out if i % 2 == 0 else r_in
        a = rot + math.pi * i / n
        pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    return pts


def quad_bez(p0, p1, p2, n=16):
    return [((1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t * t * p2[0],
             (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t * t * p2[1])
            for t in (i / n for i in range(n + 1))]


# ------------------------------------------------------------ elements --

def stars(d, rng, W, y_max, n, s):
    for _ in range(n):
        x, y = rng.uniform(0, W), rng.uniform(0, y_max) ** 1.0
        a = (1 - y / y_max) * rng.uniform(0.25, 1.0)
        r = s * rng.uniform(0.6, 1.6)
        d.ellipse((x - r, y - r, x + r, y + r), fill=(255, 244, 255, int(220 * a)))


def disc(img, cx, cy, r, top, bottom):
    g = vg(img.width, img.height, [((cy - r) / img.height, top), ((cy + r) / img.height, bottom)])
    m = mask_of(img.size, lambda d: d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=255))
    paint(img, m, g)


def streak(img, x0, x1, y, th, color, alpha, blur):
    m = mask_of(img.size, lambda d: d.rounded_rectangle((x0, y - th / 2, x1, y + th / 2), radius=th / 2, fill=255), blur)
    paint(img, m, color, alpha)


def cloud_band(img, rng, x0, x1, y, th, color, alpha, soft=0.45):
    """A soft streak of stratus cloud made of a few overlapping capsules."""
    def draw(d):
        L = x1 - x0
        for _ in range(4):
            a, b = x0 + rng.uniform(0, 0.3) * L, x1 - rng.uniform(0, 0.3) * L
            yy = y + rng.uniform(-0.5, 0.5) * th
            t = th * rng.uniform(0.45, 1.0)
            d.rounded_rectangle((a, yy - t / 2, b, yy + t / 2), radius=t / 2, fill=255)
    paint(img, mask_of(img.size, draw, th * soft), color, alpha)


def shift(m, dx, dy):
    """Move a mask without wrapping; the uncovered strip keeps its own values so edges get no rim."""
    out = m.copy()
    out.paste(m, (int(dx), int(dy)))
    return out


def puffy_cloud(img, rng, cx, cy, w, h, top, bottom, alpha=1.0, blur=2):
    def draw(d):
        n = 6
        for i in range(n):
            t = (i + 0.5) / n
            x = cx - w / 2 + w * t
            r = h * (0.35 + 0.65 * math.sin(math.pi * t)) * rng.uniform(0.8, 1.1)
            d.ellipse((x - r * 1.2, cy - r * 1.6, x + r * 1.2, cy + r * 0.4), fill=255)
        d.rectangle((0, cy, img.width, cy + h * 2), fill=0)
        d.rounded_rectangle((cx - w / 2 - h * 0.3, cy - h * 0.5, cx + w / 2 + h * 0.3, cy), radius=h * 0.25, fill=255)
    m = mask_of(img.size, draw, blur)
    g = vg(img.width, img.height, [((cy - h) / img.height, top), (cy / img.height, bottom)])
    paint(img, m, g, alpha)


def pine(d, x, yb, h, color, tiers=4, snow=None):
    tw = h * 0.035
    d.rectangle((x - tw, yb - h * 0.2, x + tw, yb), fill=color)
    for i in range(tiers):
        apex = yb - h + i * h * (0.72 / tiers)
        base = apex + h * 0.30 + i * h * 0.035
        hw = h * (0.10 + 0.065 * i)
        d.polygon([(x, apex), (x + hw, base), (x - hw, base)], fill=color)
        if snow:
            d.polygon([(x, apex), (x + hw * 0.35, apex + (base - apex) * 0.35),
                       (x - hw * 0.45, apex + (base - apex) * 0.38)], fill=snow)


def birds(d, rng, cx, cy, n, size, color, spread):
    for _ in range(n):
        x, y = cx + rng.uniform(-spread, spread), cy + rng.uniform(-spread * 0.4, spread * 0.4)
        s = size * rng.uniform(0.6, 1.2)
        flap = rng.uniform(0.15, 0.5)
        d.line([(x - s, y - s * flap), (x - s * 0.45, y - s * 0.1), (x, y + s * 0.1),
                (x + s * 0.45, y - s * 0.1), (x + s, y - s * flap)], fill=color, width=max(1, int(s * 0.18)), joint='curve')


def reflect(img, hy, tint, tint_amt, rng, wave, darken_top, darken_bot, blur):
    W, H = img.size
    hy = int(hy)
    h = H - hy
    src = img.crop((0, hy - h, W, hy)).transpose(Image.Transpose.FLIP_TOP_BOTTOM)
    out = Image.new('RGB', (W, h))
    step = max(2, H // 360)
    for y in range(0, h, step):
        k = y / h
        off = int((math.sin(y * 0.09) * 0.6 + rng.uniform(-1, 1) * 0.4) * wave * (0.2 + k))
        strip = src.crop((0, y, W, y + step))
        out.paste(strip, (off, y))
        if off > 0:
            out.paste(strip.crop((0, 0, 1, step)).resize((off, step)), (0, y))
        elif off < 0:
            out.paste(strip.crop((W - 1, 0, W, step)).resize((-off, step)), (W + off, y))
    if blur:
        out = out.filter(ImageFilter.GaussianBlur(blur))
    out = Image.blend(out, Image.new('RGB', out.size, C(tint)), tint_amt)
    dm = vmask(W, h, [(0, 1 - darken_top), (1, 1 - darken_bot)])
    out = ImageChops.multiply(out, Image.merge('RGB', (dm, dm, dm)))
    img.paste(out, (0, hy))


# ================================================================ scenes ==

DUSK = dict(hy=0.60, vpx=0.5, rw=0.55, sun=(0.5, 0.50), sun_r=0.115)


def dusk_proj(W, H, X, z, e=0.0):
    hy, vpx, rw = DUSK['hy'] * H, DUSK['vpx'] * W, DUSK['rw'] * W
    return (vpx + X * rw / z, hy + (H - hy) * (1 - e) / z)


def scene_dusk(W, H, rng):
    s = W / 1280
    hy = DUSK['hy'] * H
    img = vg(W, H, [(0, '#1b1540'), (0.22, '#3d2266'), (0.40, '#93407e'), (0.50, '#e8705e'),
                    (0.57, '#ffb070'), (0.60, '#ffd58c')])
    d = ImageDraw.Draw(img, 'RGBA')
    stars(d, rng, W, H * 0.30, 120, 1.1 * s)
    sx, sy, sr = DUSK['sun'][0] * W, DUSK['sun'][1] * H, DUSK['sun_r'] * H
    glow(img, sx, sy, W * 0.55, '#ff8a5a', 0.55, ry=H * 0.45, gamma=1.6)
    glow(img, sx, sy, sr * 2.6, '#ffd08a', 0.75, gamma=2.2)
    disc(img, sx, sy, sr, '#fff4c8', '#ffb468')
    # thin violet clouds crossing the sun and the upper sky
    for (y, x0, x1, th, a) in [(0.47, 0.30, 0.58, 0.010, 0.85), (0.505, 0.46, 0.74, 0.008, 0.8),
                               (0.53, 0.22, 0.44, 0.007, 0.6), (0.27, 0.06, 0.38, 0.012, 0.35),
                               (0.31, 0.62, 0.95, 0.010, 0.35), (0.36, 0.70, 0.88, 0.007, 0.4)]:
        cloud_band(img, rng, x0 * W, x1 * W, y * H, th * H * 1.8, '#6a2a66', a)
    for (y, x0, x1, th) in [(0.262, 0.09, 0.33, 0.006), (0.302, 0.66, 0.90, 0.006)]:
        cloud_band(img, rng, x0 * W, x1 * W, y * H, th * H * 1.5, '#ff9a8a', 0.35, soft=0.7)

    # mountains: far, mid, near (near ones rise at the sides, leaving a valley for the road)
    far = ridge(rng, W, lambda u: hy - 0.03 * H, 0.12 * H, 8, 0.52)
    fill_poly(img, far + [(W, hy + 2), (0, hy + 2)],
              vg(W, H, [(0.40, '#c26a90'), (DUSK['hy'], '#e89a8c')]))
    band(img, hy - 0.10 * H, hy + 0.002 * H, '#ffb08a', peak=0.25, a_bot=0.55)
    mid = ridge(rng, W, lambda u: hy + 0.005 * H - 0.10 * H * (abs(u - 0.5) * 2) ** 1.4, 0.08 * H, 8, 0.55)
    fill_poly(img, mid + [(W, hy + 2), (0, hy + 2)],
              vg(W, H, [(0.38, '#8c467e'), (DUSK['hy'], '#b05e84')]))
    band(img, hy - 0.06 * H, hy + 0.002 * H, '#ff9f86', peak=0.2, a_bot=0.5)
    near = ridge(rng, W, lambda u: hy + 0.01 * H - 0.24 * H * (abs(u - 0.5) * 2) ** 1.7, 0.06 * H, 8, 0.6)
    fill_poly(img, near + [(W, hy + 2), (0, hy + 2)],
              vg(W, H, [(0.30, '#4a2460'), (DUSK['hy'], '#6c3470')]))
    band(img, hy - 0.035 * H, hy + 0.002 * H, '#ff9a80', peak=0.15, a_bot=0.45)

    # ground
    fill_poly(img, [(0, hy), (W, hy), (W, H), (0, H)],
              vg(W, H, [(DUSK['hy'], '#7a3c62'), (0.70, '#3a1f44'), (1, '#150c1e')]))
    glow(img, sx, hy, W * 0.6, '#ff9a70', 0.45, ry=H * 0.045, gamma=1.5)

    # scrub
    d = ImageDraw.Draw(img, 'RGBA')
    bushes = []
    for _ in range(70):
        z = rng.uniform(1.2, 30)
        X = rng.choice([-1, 1]) * rng.uniform(1.25, 5.0)
        bushes.append((z, X, rng.uniform(0.6, 1.4)))
    for z, X, k in sorted(bushes, reverse=True):
        x, y = dusk_proj(W, H, X, z)
        r = 0.06 * H / z * k
        d.chord((x - r * 1.7, y - r, x + r * 1.7, y + r), 180, 360, fill=(36, 18, 44, 255))

    # road
    vpx = DUSK['vpx'] * W
    road = [dusk_proj(W, H, -1, 0.8), dusk_proj(W, H, 1, 0.8), (vpx + 1, hy), (vpx - 1, hy)]
    rm = poly_mask(img.size, road)
    paint(img, rm, vg(W, H, [(DUSK['hy'], '#6a4062'), (0.75, '#33223e'), (1, '#1c1426')]))
    sheen = poly_mask(img.size, [(vpx, hy), (vpx + 0.10 * W, H), (vpx - 0.10 * W, H)], blur=0.02 * W)
    sheen = ImageChops.multiply(sheen, vmask(W, H, [(DUSK['hy'], 0.9), (0.85, 0.0)]))
    paint(img, ImageChops.multiply(sheen, rm), '#ff9a6a', 0.55, mode='screen')
    d = ImageDraw.Draw(img, 'RGBA')
    for side in (-1, 1):
        d.polygon([dusk_proj(W, H, side * 0.92, 0.8), dusk_proj(W, H, side * 0.965, 0.8),
                   dusk_proj(W, H, side * 0.965, 400), dusk_proj(W, H, side * 0.92, 400)],
                  fill=rgba('#ffb877', 210))
    z0 = 0.8
    while True:
        z1 = z0 + 1.0
        if dusk_proj(W, H, 0, z0)[1] - hy < 1.0:
            break
        d.polygon([dusk_proj(W, H, -0.022, z0), dusk_proj(W, H, 0.022, z0),
                   dusk_proj(W, H, 0.022, z1), dusk_proj(W, H, -0.022, z1)], fill=rgba('#ffe7b0', 235))
        z0 = z1 + 1.7

    # telephone poles on the right
    poles = [1.1 * 1.5 ** k for k in range(11)]
    tops = []
    for z in poles:
        bx, by = dusk_proj(W, H, 1.6, z)
        tx, ty = dusk_proj(W, H, 1.6, z, e=1.85)
        wd = max(1.0, 0.016 * W / z)
        d.rectangle((bx - wd / 2, ty, bx + wd / 2, by), fill=(26, 13, 34, 255))
        cl = dusk_proj(W, H, 1.6 - 0.22, z, e=1.72)
        cr = dusk_proj(W, H, 1.6 + 0.22, z, e=1.72)
        d.rectangle((cl[0], cl[1] - wd * 0.3, cr[0], cl[1] + wd * 0.3), fill=(26, 13, 34, 255))
        tops.append((cl, cr, z))
    for (a0, a1, za), (b0, b1, zb) in zip(tops, tops[1:]):
        for p, q in ((a0, b0), (a1, b1)):
            sag = 0.06 * (H - hy) / ((za + zb) / 2)
            pts = [(p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t + sag * 4 * t * (1 - t)) for t in
                   (i / 16 for i in range(17))]
            d.line(pts, fill=(26, 13, 34, 230), width=max(1, int(1.6 * s / za ** 0.5)))

    # grass tufts in the corners
    for cx, n in ((0.04 * W, 26), (0.96 * W, 22)):
        for _ in range(n):
            x = cx + rng.uniform(-0.06, 0.06) * W
            h = rng.uniform(0.05, 0.13) * H
            lean = rng.uniform(-0.03, 0.03) * W
            w2 = 0.004 * W
            d.polygon([(x - w2, H + 2), (x + w2, H + 2), (x + lean, H - h)], fill=(20, 10, 26, 255))
    return img


def scene_neon(W, H, rng):
    s = W / 1280
    hy = 0.70 * H
    img = vg(W, H, [(0, '#0c0824'), (0.30, '#24124a'), (0.52, '#5e2076'), (0.68, '#d24f8c'), (0.70, '#ff8fb0')])
    d = ImageDraw.Draw(img, 'RGBA')
    stars(d, rng, W, H * 0.35, 90, 1.0 * s)
    mx, my, mr = 0.76 * W, 0.20 * H, 0.065 * H
    glow(img, mx, my, mr * 4.5, '#ff7ac0', 0.45, gamma=1.8)
    disc(img, mx, my, mr, '#ffe6f2', '#ffc0dc')
    for (y, x0, x1, th) in [(0.215, 0.70, 0.83, 0.006), (0.245, 0.66, 0.80, 0.005), (0.40, 0.08, 0.34, 0.006)]:
        cloud_band(img, rng, x0 * W, x1 * W, y * H, th * H * 1.6, '#3a1a5c', 0.6)

    win_cols = ['#ff5fa8', '#5ff0ff', '#ffc46b', '#c59bff', '#ffe9a8']

    def skyline(n_x, hmin, hmax, wmin, wmax, color, lit, win_alpha, antenna, signs):
        x = -rng.uniform(0, wmax) * W
        dd = ImageDraw.Draw(img, 'RGBA')
        boxes = []
        while x < W:
            bw = rng.uniform(wmin, wmax) * W
            bh = rng.uniform(hmin, hmax) * H
            top = hy - bh
            bcol = mix(color, '#4a2c6e', rng.uniform(0, 0.22))
            dd.rectangle((x, top, x + bw, hy + 2), fill=bcol)
            if lit > 0.25:
                dd.line([(x + bw - 1.5 * s, top), (x + bw - 1.5 * s, hy)], fill=(255, 120, 200, 70), width=max(1, int(2 * s)))
            kind = rng.random()
            if kind < 0.25:  # stepped top
                dd.rectangle((x + bw * 0.2, top - bh * 0.08, x + bw * 0.8, top), fill=bcol)
                top -= bh * 0.08
            elif kind < 0.4:  # spire
                dd.polygon([(x + bw * 0.35, top), (x + bw * 0.65, top), (x + bw * 0.5, top - bh * 0.18)], fill=bcol)
            if antenna and rng.random() < 0.35:
                ax = x + bw * rng.uniform(0.3, 0.7)
                dd.line([(ax, top), (ax, top - 0.03 * H)], fill=bcol, width=max(1, int(2 * s)))
                dd.ellipse((ax - 2.5 * s, top - 0.03 * H - 2.5 * s, ax + 2.5 * s, top - 0.03 * H + 2.5 * s),
                           fill=(255, 70, 110, 255))
            if lit > 0:
                ww, wh = 0.006 * W, 0.010 * H
                gx, gy = ww * 2.1, wh * 1.9
                cols = max(1, int((bw - ww) / gx))
                ox = x + (bw - cols * gx) / 2 + (gx - ww) / 2
                base_c = rng.choice(win_cols)
                yy = top + gy * 1.5
                while yy < hy - gy:
                    for i in range(cols):
                        if rng.random() < lit:
                            c = base_c if rng.random() < 0.75 else rng.choice(win_cols)
                            dd.rectangle((ox + i * gx, yy, ox + i * gx + ww, yy + wh),
                                         fill=rgba(c, win_alpha * rng.uniform(0.55, 1)))
                    yy += gy
            boxes.append((x, top, bw, bh))
            x += bw + rng.uniform(-0.004, 0.01) * W
        if signs:
            for (bx, top, bw, bh) in boxes:
                if rng.random() < signs and bw > 0.035 * W:
                    c = rng.choice(['#ff4fb0', '#4ff0ff', '#b46bff'])
                    sxx = bx + bw * rng.choice([0.08, 0.82])
                    sy0 = top + bh * rng.uniform(0.15, 0.35)
                    sy1 = sy0 + bh * rng.uniform(0.18, 0.3)
                    m = mask_of(img.size, lambda q: q.rectangle((sxx, sy0, sxx + 0.006 * W, sy1), fill=255), 6 * s)
                    paint(img, m, c, 0.9, mode='screen')
                    ImageDraw.Draw(img).rectangle((sxx + 0.0015 * W, sy0, sxx + 0.0045 * W, sy1), fill=mix(c, '#ffffff', 0.6))
        return boxes

    skyline(0, 0.12, 0.30, 0.03, 0.07, '#4c2876', 0.18, 90, False, 0)
    band(img, hy - 0.16 * H, hy, '#ff7ab0', peak=0.18, a_bot=0.42)
    skyline(0, 0.15, 0.40, 0.035, 0.08, '#2a1648', 0.33, 200, True, 0.0)
    band(img, hy - 0.07 * H, hy, '#d04a8a', peak=0.1, a_bot=0.3)
    skyline(0, 0.20, 0.55, 0.05, 0.11, '#150b28', 0.30, 240, True, 0.45)
    reflect(img, hy, '#3a1a5c', 0.35, rng, 10 * s, 0.25, 0.75, 2 * s)
    d = ImageDraw.Draw(img, 'RGBA')
    d.line([(0, hy), (W, hy)], fill=(255, 150, 200, 120), width=max(1, int(2 * s)))
    for _ in range(260):
        y = hy + (H - hy) * rng.random() ** 1.5
        x = rng.uniform(0, W)
        L = rng.uniform(0.01, 0.05) * W * (0.4 + (y - hy) / (H - hy))
        c = rng.choice(['#ff8fc8', '#7ff0ff', '#ffd08a'])
        d.line([(x, y), (x + L, y)], fill=rgba(c, rng.uniform(30, 90)), width=max(1, int(1.5 * s)))
    return img


def scene_forest(W, H, rng):
    s = W / 1280
    img = vg(W, H, [(0, '#7fb6ae'), (0.25, '#c6e0c0'), (0.45, '#f8edbe')])
    sunx, suny = 0.22 * W, 0.06 * H
    glow(img, sunx, suny, 0.65 * W, '#ffe9a8', 0.85, gamma=1.5)
    glow(img, sunx, suny, 0.16 * W, '#fffbe8', 0.9, gamma=1.3, mode='normal')
    layers = 6
    far_c, near_c = C('#a7cbb8'), C('#163c2e')
    for i in range(layers):
        t = i / (layers - 1)
        hy = H * (0.44 + 0.085 * i)
        rise = H * (0.03 + 0.07 * i)
        cx = 0.5 + (0.06 if i % 2 else -0.05)
        col = mix(far_c, near_c, t ** 0.9)
        amp = H * (0.03 + 0.015 * i)
        pts = ridge(rng, W, lambda u, hy=hy, rise=rise, cx=cx: hy - rise * (abs(u - cx) * 2) ** 1.6, amp, 7, 0.5)
        layer = Image.new('L', img.size, 0)
        ld = ImageDraw.Draw(layer)
        ld.polygon(pts + [(W, H + 2), (0, H + 2)], fill=255)
        th = H * (0.035 + 0.03 * i)
        x = -th
        n = len(pts) - 1
        while x < W + th:
            u = clamp(x / W)
            k = u * n
            j = min(n - 1, int(k))
            y = pts[j][1] + (pts[j + 1][1] - pts[j][1]) * (k - j)
            h = th * rng.uniform(0.7, 1.25)
            pine(ld, x, y + h * 0.18, h, 255)
            x += th * rng.uniform(0.22, 0.42)
        top = mix(col, '#d8ead8', 0.25 * (1 - t))
        paint(img, layer, vg(W, H, [(hy / H - 0.25, top), (hy / H + 0.15, col)]))
        if i == layers - 1:
            # light rays through the gap
            def rays(dd):
                for a0, wdt in ((0.55, 0.05), (0.72, 0.035), (0.86, 0.06), (1.02, 0.04), (1.18, 0.03)):
                    L = 1.6 * W
                    p1 = (sunx + L * math.cos(a0 - wdt), suny + L * math.sin(a0 - wdt))
                    p2 = (sunx + L * math.cos(a0 + wdt), suny + L * math.sin(a0 + wdt))
                    dd.polygon([(sunx, suny), p1, p2], fill=255)
            rm = mask_of(img.size, rays, 0.012 * W)
            rm = ImageChops.multiply(rm, vmask(W, H, [(0, 0.5), (0.5, 0.8), (1, 0.1)]))
            paint(img, rm, '#fff0b8', 0.33, mode='screen')
        if i < layers - 1:
            band(img, hy - rise * 0.1 - 0.03 * H, hy + 0.07 * H, '#eef6ea', peak=0.55 - 0.05 * i)
    d = ImageDraw.Draw(img, 'RGBA')
    for (x, h) in ((0.015, 1.02), (0.075, 0.80), (0.125, 0.62), (0.905, 0.70), (0.965, 0.95)):
        pine(d, x * W, H * 1.03, h * H, (11, 38, 28, 255), tiers=6)
    return img


def scene_ice(W, H, rng):
    s = W / 1280
    hy = 0.58 * H
    img = vg(W, H, [(0, '#0d3a5e'), (0.28, '#2f7aa0'), (0.48, '#8ccbd8'), (0.58, '#d8f2f0')])
    glow(img, 0.72 * W, 0.10 * H, 0.45 * W, '#e8fbff', 0.45, gamma=1.6)
    for (y, x0, x1, th) in [(0.14, 0.05, 0.30, 0.012), (0.19, 0.12, 0.26, 0.008), (0.09, 0.55, 0.80, 0.010)]:
        cloud_band(img, rng, x0 * W, x1 * W, y * H, th * H * 2.0, '#e6f7fb', 0.45)

    def peak(ax, ay, hwl, hwr, tone):
        left = jag_line(rng, (ax - hwl, hy + 2), (ax, ay), 6, hwl * 0.07)
        right = jag_line(rng, (ax, ay), (ax + hwr, hy + 2), 6, hwr * 0.07)
        mid = jag_line(rng, (ax, ay), (ax + hwr * 0.18, hy + 2), 6, hwr * 0.06)
        lit = vg(W, H, [(ay / H, mix('#fbfeff', tone, 0.1)), ((ay + (hy - ay) * 0.45) / H, mix('#d4e8f0', tone, 0.25)),
                        (hy / H, mix('#6f98b0', tone, 0.4))])
        fill_poly(img, left + right[1:], lit)
        shade = vg(W, H, [(ay / H, '#b4d0e2'), ((ay + (hy - ay) * 0.45) / H, '#7aa2bc'), (hy / H, '#3f6a86')])
        fill_poly(img, [(ax, ay)] + right[1:] + list(reversed(mid[1:-1])), shade, 0.9)

    peak(0.06 * W, 0.30 * H, 0.25 * W, 0.20 * W, '#9cc4dc')
    peak(0.92 * W, 0.26 * H, 0.22 * W, 0.25 * W, '#9cc4dc')
    band(img, 0.30 * H, hy, '#d8f2f0', peak=0.25, a_bot=0.5)
    peak(0.30 * W, 0.15 * H, 0.30 * W, 0.26 * W, '#7fb0cc')
    peak(0.64 * W, 0.09 * H, 0.30 * W, 0.34 * W, '#7fb0cc')
    band(img, hy - 0.12 * H, hy, '#e6f8f8', peak=0.35, a_bot=0.65)
    d = ImageDraw.Draw(img, 'RGBA')
    x = -0.01 * W
    while x < W:
        h = H * rng.uniform(0.025, 0.05)
        pine(d, x, hy + 0.004 * H, h, (31, 79, 90, 255), 3, snow=(230, 246, 250, 255))
        x += h * rng.uniform(0.15, 0.4)
    reflect(img, hy + 0.004 * H, '#2a7a8a', 0.3, rng, 4 * s, 0.1, 0.55, 1.5 * s)
    d = ImageDraw.Draw(img, 'RGBA')
    for _ in range(220):
        y = hy + (H - hy) * rng.random() ** 1.3
        x = rng.uniform(0, W)
        L = rng.uniform(0.01, 0.06) * W
        d.line([(x, y), (x + L, y)], fill=(230, 250, 255, int(rng.uniform(25, 70))), width=max(1, int(1.5 * s)))
    # snowy bank and pines in the foreground
    bank = quad_bez((-0.02 * W, 0.80 * H), (0.22 * W, 0.74 * H), (0.46 * W, 1.02 * H), 30)
    fill_poly(img, bank + [(-0.02 * W, 1.02 * H)], vg(W, H, [(0.74, '#f4fbff'), (1, '#a9cadb')]))
    bank2 = quad_bez((0.80 * W, 1.02 * H), (0.90 * W, 0.84 * H), (1.02 * W, 0.86 * H), 30)
    fill_poly(img, bank2 + [(1.02 * W, 1.02 * H)], vg(W, H, [(0.84, '#eef7fb'), (1, '#9fc2d4')]))
    d = ImageDraw.Draw(img, 'RGBA')
    for (x, y, h) in ((0.05, 0.82, 0.30), (0.11, 0.80, 0.22), (0.16, 0.81, 0.16), (0.93, 0.88, 0.26), (0.975, 0.87, 0.34)):
        pine(d, x * W, y * H, h * H, (24, 62, 74, 255), 5, snow=(236, 248, 252, 255))
    for _ in range(260):
        x, y = rng.uniform(0, W), rng.uniform(0, H)
        r = rng.uniform(0.8, 2.6) * s
        d.ellipse((x - r, y - r, x + r, y + r), fill=(255, 255, 255, int(rng.uniform(70, 190))))
    return img


def scene_ember(W, H, rng):
    s = W / 1280
    hy = 0.70 * H
    img = vg(W, H, [(0, '#6e2438'), (0.22, '#b8423a'), (0.45, '#ee8a3c'), (0.66, '#ffd896')])
    sx, sy = 0.56 * W, 0.47 * H
    glow(img, sx, sy, 0.6 * W, '#ffb24a', 0.6, ry=0.5 * H, gamma=1.5)
    glow(img, sx, sy, 0.12 * H * 2.4, '#fff0b0', 0.85, gamma=2.0)
    disc(img, sx, sy, 0.07 * H, '#fff8dc', '#ffd27a')

    def mesas(specs, top_c, bot_c, strata_c, base):
        m = Image.new('L', img.size, 0)
        dd = ImageDraw.Draw(m)
        for (x0, x1, top) in specs:
            x0, x1, top = x0 * W, x1 * W, top * H
            inset = (x1 - x0) * 0.07
            hh = base - top
            pts = [(x0, base + 2), (x0 + inset * 0.5, top + hh * 0.55), (x0 + inset * 0.65, top + hh * 0.45),
                   (x0 + inset, top + hh * 0.08), (x0 + inset * 1.1, top)]
            n = 8
            for i in range(1, n):
                pts.append((x0 + inset * 1.1 + (x1 - x0 - inset * 2.2) * i / n, top + rng.uniform(-1, 1) * hh * 0.015))
            pts += [(x1 - inset * 1.1, top), (x1 - inset, top + hh * 0.1), (x1 - inset * 0.7, top + hh * 0.5),
                    (x1 - inset * 0.45, top + hh * 0.58), (x1, base + 2)]
            dd.polygon(jag_poly(rng, pts, 2, hh * 0.01), fill=255)
        paint(img, m, vg(W, H, [(min(t for _, _, t in specs), top_c), (base / H, bot_c)]))
        stripes = Image.new('L', img.size, 0)
        sd = ImageDraw.Draw(stripes)
        y = min(t for _, _, t in specs) * H
        while y < base:
            th = rng.uniform(0.004, 0.012) * H
            sd.rectangle((0, y, W, y + th), fill=255)
            y += th + rng.uniform(0.01, 0.03) * H
        paint(img, ImageChops.multiply(stripes, m), strata_c, 0.22)

    mesas([(0.02, 0.20, 0.50), (0.36, 0.52, 0.53), (0.66, 0.90, 0.49)], '#f0a070', '#f4b07c', '#c0603e', hy)
    band(img, 0.45 * H, hy, '#ffc890', peak=0.3, a_bot=0.6)
    mesas([(-0.05, 0.12, 0.56), (0.24, 0.40, 0.60), (0.76, 1.05, 0.55)], '#c66848', '#d88058', '#8a3a24', hy)
    band(img, 0.55 * H, hy, '#ffc08a', peak=0.25, a_bot=0.55)
    # canyon floor
    fill_poly(img, [(0, hy), (W, hy), (W, H), (0, H)], vg(W, H, [(0.70, '#f0a868'), (0.85, '#c8743e'), (1, '#8a4022')]))
    path = quad_bez((0.54 * W, hy), (0.40 * W, 0.85 * H), (0.52 * W, 1.02 * H), 24)
    path2 = quad_bez((0.60 * W, 1.02 * H), (0.50 * W, 0.84 * H), (0.555 * W, hy), 24)
    fill_poly(img, path + path2, '#ffd2a0', 0.35, blur=2 * s)
    # canyon walls
    lw = [(-0.03, 0.12), (0.14, 0.13), (0.15, 0.20), (0.22, 0.21), (0.235, 0.38), (0.27, 0.40), (0.30, 0.62),
          (0.33, 0.78), (0.37, 1.02), (-0.03, 1.02)]
    rw = [(1.03, 0.26), (0.87, 0.27), (0.855, 0.36), (0.80, 0.37), (0.785, 0.55), (0.745, 0.70), (0.72, 1.02), (1.03, 1.02)]
    lpts = jag_poly(rng, [(x * W, y * H) for x, y in lw], 3, 0.008 * W)
    rpts = jag_poly(rng, [(x * W, y * H) for x, y in rw], 3, 0.008 * W)
    lm = poly_mask(img.size, lpts)
    rmk = poly_mask(img.size, rpts)
    paint(img, lm, vg(W, H, [(0.12, '#a8482c'), (0.6, '#7a2e1c'), (1, '#4a180e')]))
    paint(img, rmk, vg(W, H, [(0.26, '#7a2c1e'), (0.7, '#521a12'), (1, '#2e0c08')]))
    for m, strata in ((lm, '#5a1e12'), (rmk, '#3a100a')):
        stripes = Image.new('L', img.size, 0)
        sd = ImageDraw.Draw(stripes)
        y = 0.1 * H
        while y < H:
            th = rng.uniform(0.004, 0.01) * H
            sd.rectangle((0, y, W, y + th), fill=255)
            y += th + rng.uniform(0.015, 0.04) * H
        paint(img, ImageChops.multiply(stripes, m), strata, 0.3)
    # rim light on the edges that face the sun
    off = int(0.006 * W)
    rim_l = ImageChops.subtract(lm, shift(lm, off, 0)).filter(ImageFilter.GaussianBlur(1.5 * s))
    paint(img, rim_l, '#ffb070', 0.85, mode='screen')
    rim_r = ImageChops.subtract(rmk, shift(rmk, -off // 2, 0)).filter(ImageFilter.GaussianBlur(1.5 * s))
    paint(img, rim_r, '#ff9a5a', 0.5, mode='screen')
    # cacti
    d = ImageDraw.Draw(img, 'RGBA')
    for (cx, by, h) in ((0.44, 0.86, 0.14), (0.63, 0.77, 0.07), (0.58, 0.74, 0.045)):
        cx, by, h = cx * W, by * H, h * H
        w = h * 0.14
        col = (70, 24, 16, 255)
        d.rounded_rectangle((cx - w / 2, by - h, cx + w / 2, by), radius=w / 2, fill=col)
        d.rounded_rectangle((cx - w * 2.0, by - h * 0.55, cx - w * 1.2, by - h * 0.25), radius=w * 0.4, fill=col)
        d.rectangle((cx - w * 2.0, by - h * 0.32, cx, by - h * 0.25), fill=col)
        d.rounded_rectangle((cx + w * 1.2, by - h * 0.72, cx + w * 2.0, by - h * 0.42), radius=w * 0.4, fill=col)
        d.rectangle((cx, by - h * 0.49, cx + w * 2.0, by - h * 0.42), fill=col)
        d.ellipse((cx - w * 1.2, by - w * 0.3, cx + w * 1.2, by + w * 0.3), fill=(120, 50, 24, 90))
    # dust
    band(img, 0.58 * H, 0.90 * H, '#ffcf9a', peak=0.32)
    glow(img, sx, hy, 0.5 * W, '#ffd8a0', 0.4, ry=0.08 * H, gamma=1.4)
    d = ImageDraw.Draw(img, 'RGBA')
    for _ in range(420):
        x, y = rng.uniform(0, W), rng.uniform(0.35, 1.0) * H
        r = rng.uniform(0.5, 2.0) * s
        d.ellipse((x - r, y - r, x + r, y + r), fill=(255, 220, 170, int(rng.uniform(40, 140))))
    return img


def scene_slate(W, H, rng):
    s = W / 1280
    vpx, vpy = 0.56 * W, 0.47 * H
    f = 0.75 * W
    hc = 1.6

    def P(X, Y, Z):
        return (vpx + f * X / Z, vpy + f * (hc - Y) / Z)

    img = vg(W, H, [(0, '#0a1220'), (0.47, '#34485f'), (0.6, '#1a2433'), (1, '#0c121c')])
    glow(img, vpx, vpy, 0.35 * W, '#8aa4c0', 0.55, ry=0.25 * H, gamma=1.4)
    lights = []

    # ground
    fill_poly(img, [P(-6, 0, 2.5), P(-6, 0, 900), P(7, 0, 900), P(7, 0, 2.5)],
              vg(W, H, [(0.47, '#3a4a60'), (0.7, '#1c2636'), (1, '#0e1520')]))
    road = [P(-3.4, 0, 2.5), P(-3.4, 0, 900), P(4.4, 0, 900), P(4.4, 0, 2.5)]
    fill_poly(img, road, vg(W, H, [(0.47, '#2e3c52'), (0.7, '#141c2a'), (1, '#0a0f18')]))
    d = ImageDraw.Draw(img, 'RGBA')
    for X in (-3.4, 4.4):
        d.polygon([P(X, 0, 2.5), P(X, 0, 900), P(X + 0.15, 0, 900), P(X + 0.15, 0, 2.5)], fill=(120, 140, 165, 120))
    z = 3.0
    while z < 200:
        d.polygon([P(0.42, 0, z), P(0.58, 0, z), P(0.58, 0, z + 3), P(0.42, 0, z + 3)], fill=(190, 200, 215, 110))
        z += 7

    def facade(X, side):
        segs = []
        z = 2.5
        while z < 140:
            L = rng.uniform(7, 16) * (1 + z / 40)
            segs.append((z, z + L, rng.uniform(9, 26)))
            z += L
        dd = ImageDraw.Draw(img, 'RGBA')
        for (z0, z1, hb) in reversed(segs):
            base = rng.choice(['#1a2436', '#1e2a3e', '#222d42', '#182132'])
            dd.polygon([P(X, 0, z0), P(X, hb, z0), P(X, hb, z1), P(X, 0, z1)], fill=C(base))
            dd.line([P(X, hb, z0), P(X, hb, z1)], fill=(110, 130, 160, 90), width=max(1, int(1.5 * s)))
            # floors and windows
            y = 4.0
            while y + 1.6 < hb:
                zz = z0 + 0.8
                while zz + 1.2 < z1:
                    r = rng.random()
                    if r < 0.30:
                        c, a = rng.choice([('#ffcf7a', 235), ('#ffd99a', 220), ('#9fd0ff', 210), ('#ffb46a', 220)])
                    else:
                        c, a = '#33445c', 200
                    dd.polygon([P(X, y, zz), P(X, y + 1.6, zz), P(X, y + 1.6, zz + 1.2), P(X, y, zz + 1.2)], fill=rgba(c, a))
                    if r < 0.30 and zz < 60:
                        lights.append((X, y + 0.8, zz + 0.6, c, 0.5))
                    zz += 2.3
                y += 3.3
            # shop front
            if side > 0 and rng.random() < 0.7 and z0 < 70:
                sc = rng.choice(['#4fe0ff', '#ff4fb0', '#8a7bff'])
                za, zb = z0 + 1.0, min(z1 - 1.0, z0 + 6)
                dd.polygon([P(X, 0.2, za), P(X, 2.8, za), P(X, 2.8, zb), P(X, 0.2, zb)], fill=rgba('#ffd8a0', 70))
                m = poly_mask(img.size, [P(X, 3.3, za), P(X, 3.55, za), P(X, 3.55, zb), P(X, 3.3, zb)], blur=4 * s)
                paint(img, m, sc, 0.9, mode='screen')
                dd.polygon([P(X, 3.37, za), P(X, 3.48, za), P(X, 3.48, zb), P(X, 3.37, zb)], fill=mix(sc, '#ffffff', 0.5))
                lights.append((X, 3.4, (za + zb) / 2, sc, 1.2))
    facade(-6.0, -1)
    facade(7.0, 1)
    # far buildings across the end of the street, in fog
    d = ImageDraw.Draw(img, 'RGBA')
    x = P(-6, 0, 140)[0]
    while x < P(7, 0, 140)[0]:
        bw = rng.uniform(0.01, 0.025) * W
        bh = rng.uniform(0.03, 0.08) * H
        d.rectangle((x, vpy + 0.01 * H - bh, x + bw, vpy + 0.012 * H), fill=(60, 78, 100, 200))
        x += bw
    glow(img, vpx, vpy, 0.18 * W, '#9ab4cc', 0.5, ry=0.1 * H, gamma=1.3)
    # street lamps
    for X, zs in ((-3.0, (5, 11, 17, 23, 29, 35)), (4.0, (8, 14, 20, 26, 32))):
        for z in zs:
            b, t = P(X, 0, z), P(X, 5.0, z)
            wd = max(1, 0.12 * f / z)
            d.rectangle((b[0] - wd / 2, t[1], b[0] + wd / 2, b[1]), fill=(14, 20, 30, 255))
            hx = P(X + (0.5 if X < 0 else -0.5), 5.0, z)
            d.line([t, hx], fill=(14, 20, 30, 255), width=int(wd))
            glow(img, hx[0], hx[1] + wd, 2.2 * f / z, '#ffc878', 0.7, gamma=1.8)
            glow(img, hx[0], hx[1] + wd, 0.45 * f / z, '#fff0c8', 1.0, gamma=1.2)
            lights.append((X + (0.5 if X < 0 else -0.5), 5.0, z, '#ffd090', 2.5))
            cone = poly_mask(img.size, [hx, P(X - 1.4, 0, z - 1.2), P(X + 1.6, 0, z - 1.2), P(X + 1.6, 0, z + 1.2),
                                        P(X - 1.4, 0, z + 1.2)], blur=0.01 * W)
            paint(img, cone, '#ffc878', 0.12, mode='screen')
    # tail lights in the distance
    for X, z in ((1.0, 24), (1.7, 24)):
        p = P(X, 0.8, z)
        glow(img, p[0], p[1], 0.9 * f / z, '#ff3040', 0.9, gamma=1.6)
        lights.append((X, 0.8, z, '#ff3040', 1.2))
    # wet reflections: smeared mirror images of the lights
    refl = Image.new('RGB', img.size, (0, 0, 0))
    rd = ImageDraw.Draw(refl)
    for (X, Y, Z, c, k) in lights:
        by = P(X, 0, Z)[1]
        mx, my = P(X, -Y, Z)
        w = max(1.0, 0.10 * k * f / Z)
        hh = (my - by) * 0.45
        rd.ellipse((mx - w, my - hh, mx + w, my + hh), fill=mix('#000000', c, min(0.6, 0.2 + 0.18 * k)))
    refl = refl.filter(ImageFilter.GaussianBlur(3 * s))
    ground = poly_mask(img.size, [P(-6, 0, 2.5), P(-6, 0, 900), P(7, 0, 900), P(7, 0, 2.5)])
    paint(img, ground, ImageChops.screen(img, refl))
    band(img, vpy - 0.12 * H, vpy + 0.08 * H, '#7a92ac', peak=0.32)
    # rain
    d = ImageDraw.Draw(img, 'RGBA')
    for _ in range(1500):
        x, y = rng.uniform(-0.05, 1.05) * W, rng.uniform(-0.05, 1.0) * H
        L = rng.uniform(0.02, 0.05) * H
        d.line([(x, y), (x - L * 0.18, y + L)], fill=(200, 220, 255, int(rng.uniform(25, 85))), width=max(1, int(s)))
    return img


def scene_gold(W, H, rng):
    s = W / 1280
    hy = 0.64 * H
    img = vg(W, H, [(0, '#d6603a'), (0.28, '#f29652'), (0.52, '#ffcf88'), (0.64, '#fff0c0')])
    sx, sy, sr = 0.68 * W, 0.53 * H, 0.14 * H
    glow(img, sx, sy, 0.7 * W, '#ffbe6a', 0.65, ry=0.55 * H, gamma=1.4)
    glow(img, sx, sy, sr * 2.2, '#fff3c8', 0.9, gamma=2.0)
    disc(img, sx, sy, sr, '#fffbe8', '#ffe39a')
    for (y, x0, x1, th, a) in [(0.20, 0.05, 0.40, 0.012, 0.45), (0.24, 0.12, 0.30, 0.007, 0.4),
                               (0.15, 0.55, 0.92, 0.010, 0.35), (0.50, 0.50, 0.86, 0.008, 0.45)]:
        cloud_band(img, rng, x0 * W, x1 * W, y * H, th * H * 1.8, '#c8583a', a)
    d = ImageDraw.Draw(img, 'RGBA')
    birds(d, rng, 0.40 * W, 0.24 * H, 6, 0.012 * W, (90, 40, 30, 220), 0.06 * W)
    h1 = ridge(rng, W, lambda u: hy, 0.04 * H, 7, 0.45)
    fill_poly(img, h1 + [(W, hy + 2), (0, hy + 2)], '#e7a160', 0.9)
    h2 = ridge(rng, W, lambda u: hy + 0.005 * H, 0.025 * H, 7, 0.45)
    fill_poly(img, h2 + [(W, hy + 2), (0, hy + 2)], '#d88648', 0.9)
    fill_poly(img, [(0, hy), (W, hy), (W, H), (0, H)], vg(W, H, [(0.64, '#f2b850'), (0.8, '#d48a2a'), (1, '#8a4a18')]))
    glow(img, sx, hy, 0.6 * W, '#fff0b0', 0.55, ry=0.06 * H, gamma=1.4)
    # field rows and stalks
    d = ImageDraw.Draw(img, 'RGBA')
    Hc = H - hy
    strokes = []
    for _ in range(5200):
        z = 1.0 / rng.uniform(0.03, 1.15)
        strokes.append((z, rng.uniform(-0.02, 1.02) * W))
    pal = ['#ffd370', '#f6be52', '#e8a23c', '#ffe7a0', '#c8802a']
    for z, x in sorted(strokes, reverse=True):
        y = hy + Hc / z
        L = 0.07 * H / z
        c = rng.choice(pal)
        lean = rng.uniform(-0.25, 0.25) * L
        d.line([(x, y), (x + lean, y - L)], fill=rgba(c, 150), width=max(1, int(2.2 * s / z ** 0.6)))
    # the lone tree on a knoll
    tx, ty = 0.27 * W, hy + 0.025 * H
    d.ellipse((tx - 0.16 * W, ty - 0.03 * H, tx + 0.16 * W, ty + 0.05 * H), fill=(184, 112, 40, 120))
    trunk = (70, 36, 22, 255)
    d.polygon([(tx - 0.012 * W, ty), (tx + 0.012 * W, ty), (tx + 0.005 * W, ty - 0.20 * H), (tx - 0.005 * W, ty - 0.20 * H)], fill=trunk)
    d.line([(tx, ty - 0.12 * H), (tx - 0.05 * W, ty - 0.22 * H)], fill=trunk, width=int(5 * s))
    d.line([(tx, ty - 0.15 * H), (tx + 0.05 * W, ty - 0.24 * H)], fill=trunk, width=int(4 * s))
    blobs = []
    for k in range(26):
        u = (k + 0.5) / 26 * 2 - 1
        x = tx + u * 0.11 * W + rng.uniform(-0.01, 0.01) * W
        y = ty - 0.265 * H - (1 - u * u) * 0.035 * H + rng.uniform(-0.012, 0.012) * H
        r = rng.uniform(0.028, 0.042) * H * (1.15 - 0.4 * abs(u))
        blobs.append((x, y, r))
    canopy = mask_of(img.size, lambda q: ([q.ellipse((x - r * 1.5, y - r, x + r * 1.5, y + r), fill=255) for x, y, r in blobs],
                                          q.rounded_rectangle((tx - 0.12 * W, ty - 0.27 * H, tx + 0.12 * W, ty - 0.235 * H),
                                                              radius=0.017 * H, fill=255)))
    paint(img, canopy, vg(W, H, [(0.15, '#6a3a1e'), (0.45, '#3e2014')]))
    rim2 = ImageChops.subtract(canopy, shift(canopy, int(-0.006 * W), int(0.003 * H))).filter(ImageFilter.GaussianBlur(2 * s))
    paint(img, rim2, '#ffb060', 0.7, mode='screen')
    # foreground stalks with grain heads
    d = ImageDraw.Draw(img, 'RGBA')
    for cx, n in ((0.08, 18), (0.93, 16), (0.55, 6)):
        for _ in range(n):
            x0 = (cx + rng.uniform(-0.07, 0.07)) * W
            h = rng.uniform(0.18, 0.36) * H
            bend = rng.uniform(-0.05, 0.05) * W
            pts = quad_bez((x0, H + 5), (x0, H - h * 0.6), (x0 + bend, H - h), 12)
            tone = rng.random()
            col = rgba(mix('#7a3e12', '#a85e20', tone), 255)
            grain = rgba(mix('#b8701e', '#e8a640', tone), 255)
            d.line(pts, fill=col, width=max(1, int(2.5 * s)))
            hx, hy2 = pts[-1]
            ang = math.atan2(pts[-1][1] - pts[-3][1], pts[-1][0] - pts[-3][0])
            ca, sa = math.cos(ang), math.sin(ang)
            g = 0.0105 * H
            for k in range(8):
                px, py = hx + ca * k * g * 0.8, hy2 + sa * k * g * 0.8
                for side in (-1, 1):
                    ox, oy = -sa * side * g * 0.45, ca * side * g * 0.45
                    d.polygon(ellipse_poly(px + ox, py + oy, g * 0.95, g * 0.45, ang + side * 0.45, 16), fill=grain)
            tip = (hx + ca * 8 * g * 0.8, hy2 + sa * 8 * g * 0.8)
            for side in (-1, 0, 1):
                a2 = ang + side * 0.12
                d.line([tip, (tip[0] + math.cos(a2) * g * 3, tip[1] + math.sin(a2) * g * 3)], fill=grain, width=max(1, int(s)))
    return img


def scene_berry(W, H, rng):
    s = W / 1280
    img = vg(W, H, [(0, '#1a0e2c'), (0.5, '#2e1848'), (0.8, '#24123a')])
    glow(img, 0.5 * W, 0.0, 0.8 * W, '#ff4fb0', 0.55, ry=0.35 * H, gamma=1.3)
    glow(img, 0.15 * W, 0.6 * H, 0.35 * W, '#8a4bff', 0.45, gamma=1.4)
    glow(img, 0.88 * W, 0.55 * H, 0.35 * W, '#5a6bff', 0.35, gamma=1.4)
    d = ImageDraw.Draw(img, 'RGBA')
    # LED strip along the ceiling line
    m = mask_of(img.size, lambda q: q.rectangle((0, 0.045 * H, W, 0.055 * H), fill=255), 10 * s)
    paint(img, m, hg(W, H, [(0, '#ff4fb0'), (0.5, '#c86bff'), (1, '#ff4fb0')]), 0.9, mode='screen')
    d.rectangle((0, 0.048 * H, W, 0.052 * H), fill=(255, 210, 240, 255))
    # hexagon acoustic panels
    r = 0.068 * H
    hw = r * math.sqrt(3) / 2
    cx0, cy0 = 0.17 * W, 0.36 * H
    cells = [(0, 0), (1, 0), (-1, 0), (0.5, -1), (-0.5, -1), (0.5, 1), (1.5, 1), (-0.5, 1)]
    for i, (cx, cy) in enumerate(cells):
        x, y = cx0 + cx * 2 * hw * 1.06, cy0 + cy * 1.5 * r * 1.06
        pts = [(x + r * math.cos(math.pi / 6 + k * math.pi / 3), y + r * math.sin(math.pi / 6 + k * math.pi / 3)) for k in range(6)]
        c = ['#3a1f5a', '#552a78', '#2f1a4c', '#6a2c84'][i % 4]
        d.polygon(pts, fill=C(c))
        d.line(pts[3:6] + pts[:1], fill=(255, 120, 210, 150), width=max(1, int(2 * s)))
    # fairy lights
    p0, p1 = (0.30 * W, 0.10 * H), (0.62 * W, 0.12 * H)
    pts = [(p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t + 0.08 * H * 4 * t * (1 - t)) for t in (i / 40 for i in range(41))]
    d.line(pts, fill=(60, 30, 70, 255), width=max(1, int(1.5 * s)))
    for i in range(1, 40, 3):
        x, y = pts[i]
        glow(img, x, y, 0.012 * W, '#ffd38a', 0.8, gamma=1.4)
        ImageDraw.Draw(img).ellipse((x - 2 * s, y - 2 * s, x + 2 * s, y + 2 * s), fill=(255, 240, 200))
    # neon ring behind the chair
    rx, ry, rr = 0.5 * W, 0.33 * H, 0.17 * H
    ring = mask_of(img.size, lambda q: q.ellipse((rx - rr, ry - rr, rx + rr, ry + rr), outline=255, width=int(0.012 * H)), 14 * s)
    paint(img, ring, '#ff5fc8', 1.0, mode='screen')
    ImageDraw.Draw(img).ellipse((rx - rr, ry - rr, rx + rr, ry + rr), outline=(255, 200, 240), width=int(0.006 * H))
    d = ImageDraw.Draw(img, 'RGBA')
    # shelves with books, a plant and toys
    for sy in (0.30, 0.50):
        y = sy * H
        d.rectangle((0.68 * W, y, 0.95 * W, y + 0.014 * H), fill=(58, 34, 80, 255))
        d.line([(0.68 * W, y), (0.95 * W, y)], fill=(255, 150, 220, 160), width=max(1, int(2 * s)))
        x = 0.695 * W
        while x < 0.80 * W:
            bw = rng.uniform(0.008, 0.016) * W
            bh = rng.uniform(0.07, 0.11) * H
            c = rng.choice(['#7a3a8a', '#c24a7a', '#3a6a8a', '#e08aa0', '#5a4aa0', '#2a8a7a'])
            lean = 0 if rng.random() > 0.15 else 0.01 * W
            d.polygon([(x, y), (x + bw, y), (x + bw + lean, y - bh), (x + lean, y - bh)], fill=C(c))
            d.line([(x + bw * 0.5 + lean * 0.5, y - bh * 0.3), (x + bw * 0.5 + lean * 0.5, y - bh * 0.7)],
                   fill=(255, 255, 255, 50), width=max(1, int(bw * 0.2)))
            x += bw + 0.002 * W
    # plant on top shelf
    px, py = 0.88 * W, 0.30 * H
    d.polygon([(px - 0.02 * W, py - 0.05 * H), (px + 0.02 * W, py - 0.05 * H), (px + 0.015 * W, py), (px - 0.015 * W, py)], fill=(200, 110, 150, 255))
    for k in range(9):
        a = -math.pi / 2 + (k - 4) * 0.32
        d.polygon(leaf_poly(px, py - 0.05 * H, 0.07 * H, 0.025 * H, a + rng.uniform(-0.1, 0.1)), fill=rgba(mix('#2a9a6a', '#7ae0a0', k % 3 / 3), 255))
    # cube figures and a small speaker on the lower shelf
    y = 0.50 * H
    d.rounded_rectangle((0.84 * W, y - 0.05 * H, 0.875 * W, y), radius=4 * s, fill=(255, 200, 90, 255))
    d.ellipse((0.849 * W, y - 0.038 * H, 0.856 * W, y - 0.030 * H), fill=(40, 20, 40, 255))
    d.ellipse((0.859 * W, y - 0.038 * H, 0.866 * W, y - 0.030 * H), fill=(40, 20, 40, 255))
    d.rounded_rectangle((0.89 * W, y - 0.09 * H, 0.935 * W, y), radius=6 * s, fill=(30, 22, 44, 255))
    d.ellipse((0.898 * W, y - 0.06 * H, 0.927 * W, y - 0.012 * H), fill=(60, 44, 80, 255))
    d.ellipse((0.906 * W, y - 0.047 * H, 0.919 * W, y - 0.025 * H), fill=(20, 14, 30, 255))
    # big floor plant left
    for k in range(14):
        a = -math.pi / 2 + (k - 6.5) * 0.17 + rng.uniform(-0.05, 0.05)
        d.polygon(leaf_poly(0.05 * W, 0.86 * H, rng.uniform(0.25, 0.38) * H, 0.05 * H, a), fill=rgba(mix('#1a5a44', '#3aa070', rng.random()), 255))
    # the empty chair
    cm = Image.new('L', img.size, 0)
    cd = ImageDraw.Draw(cm)
    cd.rounded_rectangle((0.40 * W, 0.30 * H, 0.60 * W, 1.0 * H), radius=0.05 * W, fill=255)
    cd.polygon([(0.40 * W, 0.46 * H), (0.365 * W, 0.50 * H), (0.37 * W, 0.80 * H), (0.40 * W, 0.84 * H)], fill=255)
    cd.polygon([(0.60 * W, 0.46 * H), (0.635 * W, 0.50 * H), (0.63 * W, 0.80 * H), (0.60 * W, 0.84 * H)], fill=255)
    paint(img, cm, vg(W, H, [(0.30, '#2c1c40'), (0.9, '#140c20')]))
    d = ImageDraw.Draw(img, 'RGBA')
    d.rounded_rectangle((0.45 * W, 0.335 * H, 0.55 * W, 0.42 * H), radius=0.02 * W, fill=(48, 30, 66, 255))
    for x in (0.425, 0.565):
        d.rounded_rectangle((x * W, 0.45 * H, (x + 0.01) * W, 0.95 * H), radius=0.005 * W, fill=(214, 64, 150, 255))
    d.rounded_rectangle((0.445 * W, 0.47 * H, 0.555 * W, 0.95 * H), radius=0.02 * W, fill=(36, 22, 52, 255))
    edge = ImageChops.subtract(cm, shift(cm, int(0.005 * W), 0)).filter(ImageFilter.GaussianBlur(2 * s))
    paint(img, edge, '#ff6ac8', 0.85, mode='screen')
    edge = ImageChops.subtract(cm, shift(cm, -int(0.004 * W), 0)).filter(ImageFilter.GaussianBlur(2 * s))
    paint(img, edge, '#7a7bff', 0.7, mode='screen')
    # desk
    fill_poly(img, [(0, 0.80 * H), (W, 0.80 * H), (W, 0.90 * H), (0, 0.90 * H)], vg(W, H, [(0.80, '#3e2456'), (0.90, '#261638')]))
    fill_poly(img, [(0, 0.90 * H), (W, 0.90 * H), (W, H), (0, H)], vg(W, H, [(0.90, '#1a0f26'), (1, '#0e0816')]))
    d = ImageDraw.Draw(img, 'RGBA')
    d.line([(0, 0.80 * H), (W, 0.80 * H)], fill=(255, 140, 220, 140), width=max(1, int(2 * s)))
    d.line([(0, 0.90 * H), (W, 0.90 * H)], fill=(255, 120, 210, 200), width=max(1, int(3 * s)))
    # keyboard with underglow
    kb = (0.36 * W, 0.835 * H, 0.60 * W, 0.872 * H)
    m = mask_of(img.size, lambda q: q.rounded_rectangle((kb[0] - 0.01 * W, kb[1], kb[2] + 0.01 * W, kb[3] + 0.012 * H), radius=8 * s, fill=255), 10 * s)
    paint(img, m, hg(W, H, [(0.36, '#ff4fb0'), (0.48, '#5ff0ff'), (0.60, '#b46bff')]), 0.9, mode='screen')
    d.rounded_rectangle(kb, radius=6 * s, fill=(22, 14, 32, 255))
    d.line([(kb[0] + 6 * s, kb[1] + 2 * s), (kb[2] - 6 * s, kb[1] + 2 * s)], fill=(120, 90, 160, 255), width=max(1, int(2 * s)))
    # mouse and mug
    d.ellipse((0.65 * W, 0.84 * H, 0.675 * W, 0.875 * H), fill=(26, 18, 38, 255))
    glow(img, 0.662 * W, 0.875 * H, 0.025 * W, '#5ff0ff', 0.6, ry=0.01 * H)
    d = ImageDraw.Draw(img, 'RGBA')
    d.rounded_rectangle((0.27 * W, 0.80 * H, 0.31 * W, 0.865 * H), radius=4 * s, fill=(240, 220, 236, 255))
    d.arc((0.30 * W, 0.815 * H, 0.325 * W, 0.85 * H), -80, 80, fill=(240, 220, 236, 255), width=int(4 * s))
    d.ellipse((0.27 * W, 0.795 * H, 0.31 * W, 0.81 * H), fill=(90, 50, 40, 255))
    for k in range(2):
        x = 0.283 * W + k * 0.014 * W
        d.line(quad_bez((x, 0.79 * H), (x - 0.01 * W, 0.76 * H), (x + 0.004 * W, 0.73 * H), 10), fill=(255, 230, 255, 70), width=int(3 * s))
    # desk lamp
    base = (0.14 * W, 0.80 * H)
    j1 = (0.12 * W, 0.62 * H)
    head = (0.22 * W, 0.54 * H)
    d.ellipse((base[0] - 0.035 * W, base[1] - 0.012 * H, base[0] + 0.035 * W, base[1] + 0.01 * H), fill=(30, 20, 40, 255))
    d.line([base, j1, head], fill=(40, 28, 54, 255), width=int(7 * s), joint='curve')
    cone = [(head[0] - 0.02 * W, head[1] - 0.02 * H), (head[0] + 0.035 * W, head[1] - 0.01 * H),
            (head[0] + 0.05 * W, head[1] + 0.05 * H), (head[0] - 0.01 * W, head[1] + 0.06 * H)]
    beam = poly_mask(img.size, [(head[0] + 0.02 * W, head[1] + 0.05 * H), (head[0] - 0.08 * W, 0.86 * H),
                                (head[0] + 0.20 * W, 0.86 * H)], blur=0.02 * W)
    paint(img, beam, '#ffd29a', 0.35, mode='screen')
    glow(img, head[0] + 0.03 * W, 0.83 * H, 0.14 * W, '#ffcf8a', 0.55, ry=0.04 * H)
    d = ImageDraw.Draw(img, 'RGBA')
    d.polygon(cone, fill=(60, 40, 76, 255))
    glow(img, head[0] + 0.02 * W, head[1] + 0.055 * H, 0.03 * W, '#fff0c8', 0.9, gamma=1.3)
    # mic on a boom arm
    d = ImageDraw.Draw(img, 'RGBA')
    d.line([(0.86 * W, 0.80 * H), (0.80 * W, 0.50 * H), (0.70 * W, 0.47 * H)], fill=(24, 16, 34, 255), width=int(6 * s), joint='curve')
    d.rounded_rectangle((0.665 * W, 0.44 * H, 0.70 * W, 0.58 * H), radius=0.017 * W, fill=(36, 30, 50, 255))
    for k in range(6):
        y = 0.46 * H + k * 0.012 * H
        d.line([(0.67 * W, y), (0.695 * W, y)], fill=(80, 70, 100, 255), width=max(1, int(2 * s)))
    d.line([(0.666 * W, 0.45 * H), (0.666 * W, 0.57 * H)], fill=(255, 120, 210, 140), width=max(1, int(2 * s)))
    return img


def screen_art(w, h, rng, hue='blue'):
    img = vg(w, h, [(0, '#081a4a'), (0.6, '#1a5aa8'), (1, '#36c0e8')] if hue == 'blue' else
             [(0, '#140a3a'), (0.6, '#3a2a9a'), (1, '#7a5cff')])
    m1 = ridge(rng, w, lambda u: h * 0.75, h * 0.25, 6, 0.5)
    fill_poly(img, m1 + [(w, h), (0, h)], '#0a2458', 0.9)
    m2 = ridge(rng, w, lambda u: h * 0.88, h * 0.14, 6, 0.5)
    fill_poly(img, m2 + [(w, h), (0, h)], '#061436', 1.0)
    cx, cy, r = w * 0.5, h * 0.42, h * 0.22
    ring = mask_of(img.size, lambda q: q.ellipse((cx - r, cy - r, cx + r, cy + r), outline=255, width=max(2, int(h * 0.03))), h * 0.02)
    paint(img, ring, '#7ff0ff', 1.0, mode='screen')
    ImageDraw.Draw(img).ellipse((cx - r, cy - r, cx + r, cy + r), outline=(220, 250, 255), width=max(1, int(h * 0.012)))
    glow(img, cx, cy, r * 0.9, '#9ff4ff', 0.6, gamma=1.6)
    d = ImageDraw.Draw(img, 'RGBA')
    for k in range(6):
        x = w * rng.uniform(0, 1)
        d.polygon([(x, 0), (x + w * 0.05, 0), (x - w * 0.25, h), (x - w * 0.3, h)], fill=(160, 230, 255, 28))
    return img


def scene_arena(W, H, rng):
    s = W / 1280
    img = vg(W, H, [(0, '#03051a'), (0.45, '#0b1640'), (0.62, '#0a1236'), (1, '#03040c')])
    glow(img, 0.5 * W, 0.35 * H, 0.65 * W, '#1e4cff', 0.5, ry=0.42 * H, gamma=1.4)
    d = ImageDraw.Draw(img, 'RGBA')
    # screens
    sc = (int(0.31 * W), int(0.14 * H), int(0.69 * W), int(0.50 * H))
    glow(img, (sc[0] + sc[2]) / 2, (sc[1] + sc[3]) / 2, 0.36 * W, '#3a7aff', 0.6, ry=0.32 * H, gamma=1.5)
    d = ImageDraw.Draw(img, 'RGBA')
    d.rounded_rectangle((sc[0] - 0.008 * W, sc[1] - 0.008 * W, sc[2] + 0.008 * W, sc[3] + 0.008 * W), radius=8 * s, fill=(10, 14, 32, 255))
    art = screen_art(sc[2] - sc[0], sc[3] - sc[1], rng)
    img.paste(art, sc[:2])
    for k, (x0, x1, hue, acc) in enumerate(((0.05, 0.27, 'blue', '#2a8cff'), (0.73, 0.95, 'violet', '#00d1c1'))):
        b = (int(x0 * W), int(0.20 * H), int(x1 * W), int(0.42 * H))
        d.rounded_rectangle((b[0] - 0.006 * W, b[1] - 0.006 * W, b[2] + 0.006 * W, b[3] + 0.006 * W), radius=6 * s, fill=(10, 14, 32, 255))
        panel = vg(b[2] - b[0], b[3] - b[1], [(0, '#0a1640'), (1, mix(acc, '#000000', 0.4))])
        pd = ImageDraw.Draw(panel, 'RGBA')
        pw, ph = panel.size
        cx, cy = pw / 2, ph / 2
        sh = [(cx - ph * 0.28, cy - ph * 0.32), (cx + ph * 0.28, cy - ph * 0.32), (cx + ph * 0.28, cy + ph * 0.02), (cx, cy + ph * 0.36), (cx - ph * 0.28, cy + ph * 0.02)]
        pd.polygon(sh, fill=rgba(acc, 90), outline=rgba('#e8f6ff', 255), width=max(2, int(4 * s)))
        if k == 0:
            pd.polygon([(cx - ph * 0.14, cy - ph * 0.12), (cx, cy + ph * 0.06), (cx + ph * 0.14, cy - ph * 0.12), (cx + ph * 0.14, cy - ph * 0.02), (cx, cy + ph * 0.16), (cx - ph * 0.14, cy - ph * 0.02)], fill=(232, 246, 255, 255))
        else:
            pd.polygon([(cx + ph * 0.13 * math.cos(a), cy - ph * 0.02 + ph * 0.13 * math.sin(a)) for a in (i * math.pi / 3 for i in range(6))], fill=(232, 246, 255, 255))
        img.paste(panel, b[:2])
    # truss with spotlights
    d = ImageDraw.Draw(img, 'RGBA')
    d.rectangle((0, 0.03 * H, W, 0.075 * H), fill=(16, 20, 40, 255))
    x = 0
    while x < W:
        d.line([(x, 0.03 * H), (x + 0.02 * W, 0.075 * H), (x + 0.04 * W, 0.03 * H)], fill=(40, 48, 80, 255), width=max(1, int(2 * s)))
        x += 0.04 * W
    spots = [0.12, 0.24, 0.36, 0.64, 0.76, 0.88]
    targets = [0.62, 0.30, 0.78, 0.22, 0.70, 0.38]
    cols = ['#2a8cff', '#7a4dff', '#22d3ee', '#22d3ee', '#7a4dff', '#2a8cff']
    for sx, tx, c in zip(spots, targets, cols):
        beam = poly_mask(img.size, [(sx * W, 0.075 * H), ((tx - 0.07) * W, 0.86 * H), ((tx + 0.07) * W, 0.86 * H)], blur=0.012 * W)
        beam = ImageChops.multiply(beam, vmask(W, H, [(0.07, 1), (0.86, 0.25)]))
        paint(img, beam, c, 0.5, mode='screen')
        glow(img, sx * W, 0.08 * H, 0.03 * W, '#e0f0ff', 1.0, gamma=1.2)
    # stage
    top = [(0.08 * W, 0.60 * H), (0.92 * W, 0.60 * H), (1.04 * W, 0.80 * H), (-0.04 * W, 0.80 * H)]
    fill_poly(img, top, vg(W, H, [(0.60, '#18224e'), (0.80, '#0a0f26')]))
    rf = art.transpose(Image.Transpose.FLIP_TOP_BOTTOM).resize((sc[2] - sc[0], int(0.16 * H)))
    rlayer = Image.new('RGB', img.size)
    rlayer.paste(rf, (sc[0], int(0.605 * H)))
    rlayer = rlayer.filter(ImageFilter.GaussianBlur(4 * s))
    paint(img, ImageChops.multiply(poly_mask(img.size, top), vmask(W, H, [(0.6, 0.45), (0.78, 0)])), rlayer, 1.0, mode='screen')
    d = ImageDraw.Draw(img, 'RGBA')
    d.rectangle((0, 0.80 * H, W, 0.87 * H), fill=(7, 10, 24, 255))
    for y, c in ((0.80, '#3ad7ff'), (0.868, '#2a6aff')):
        m = mask_of(img.size, lambda q, y=y: q.rectangle((0, y * H - 2 * s, W, y * H + 2 * s), fill=255), 8 * s)
        paint(img, m, c, 1.0, mode='screen')
        ImageDraw.Draw(img).line([(0, y * H), (W, y * H)], fill=mix(c, '#ffffff', 0.5), width=max(1, int(2 * s)))
    # team desks with empty chairs
    d = ImageDraw.Draw(img, 'RGBA')
    for x0, x1, acc in ((0.12, 0.43, '#2a8cff'), (0.57, 0.88, '#00d1c1')):
        n = 5
        for i in range(n):
            cx = (x0 + (x1 - x0) * (i + 0.5) / n) * W
            d.rounded_rectangle((cx - 0.022 * W, 0.47 * H, cx + 0.022 * W, 0.58 * H), radius=0.012 * W, fill=(20, 28, 62, 255), outline=rgba(acc, 160), width=max(1, int(2 * s)))
            d.rectangle((cx - 0.026 * W, 0.525 * H, cx + 0.026 * W, 0.555 * H), fill=(12, 16, 34, 255))
            d.line([(cx - 0.026 * W, 0.525 * H), (cx + 0.026 * W, 0.525 * H)], fill=rgba(acc, 200), width=max(1, int(2 * s)))
        d.polygon([(x0 * W, 0.555 * H), (x1 * W, 0.555 * H), (x1 * W, 0.655 * H), (x0 * W, 0.655 * H)], fill=(12, 18, 44, 255))
        m = mask_of(img.size, lambda q: q.rectangle((x0 * W, 0.645 * H, x1 * W, 0.652 * H), fill=255), 6 * s)
        paint(img, m, acc, 1.0, mode='screen')
        d = ImageDraw.Draw(img, 'RGBA')
        d.line([(x0 * W, 0.556 * H), (x1 * W, 0.556 * H)], fill=rgba(acc, 220), width=max(1, int(2 * s)))
    band(img, 0.50 * H, 0.80 * H, '#2a50c0', peak=0.18)
    # crowd silhouettes
    d = ImageDraw.Draw(img, 'RGBA')
    for row, (y, r, dark) in enumerate(((0.905, 0.026, (4, 6, 16, 255)), (0.975, 0.032, (2, 3, 9, 255)))):
        x = -rng.uniform(0, 0.03) * W
        while x < W + 0.03 * W:
            rr = r * H * rng.uniform(0.9, 1.1)
            yy = y * H + rng.uniform(-0.01, 0.01) * H
            d.ellipse((x - rr, yy - rr, x + rr, yy + rr), fill=(40, 90, 200, 200))
            d.ellipse((x - rr, yy - rr + 2 * s, x + rr, yy + rr + 2 * s), fill=dark)
            d.rounded_rectangle((x - rr * 2.0, yy + rr * 0.9, x + rr * 2.0, H + 0.1 * H), radius=rr, fill=dark)
            if rng.random() < 0.08:
                px, py = x + rr * 0.8, yy - rr * 2.4
                d.line([(x + rr, yy + rr), (px, py + rr * 0.6)], fill=dark, width=int(rr * 0.5))
                d.rounded_rectangle((px - rr * 0.35, py - rr * 0.5, px + rr * 0.35, py + rr * 0.5), radius=2 * s, fill=(200, 230, 255, 255))
            x += rr * 2.6 * rng.uniform(0.9, 1.2)
    return img


def scene_ocean(W, H, rng):
    s = W / 1280
    hy = 0.62 * H
    img = vg(W, H, [(0, '#2d3a6e'), (0.28, '#6a5f9a'), (0.47, '#d48aa0'), (0.58, '#ffc8a0'), (0.62, '#ffe2b8')])
    sx, sy, sr = 0.30 * W, hy - 0.025 * H, 0.06 * H
    glow(img, sx, sy, 0.55 * W, '#ffc49a', 0.6, ry=0.35 * H, gamma=1.5)
    glow(img, sx, sy, sr * 3, '#fff0d0', 0.9, gamma=2.0)
    disc(img, sx, sy, sr, '#fffaf0', '#ffe2b0')
    for (cx, cy, w, h) in ((0.18, 0.22, 0.30, 0.05), (0.62, 0.16, 0.36, 0.06), (0.48, 0.36, 0.22, 0.035), (0.86, 0.32, 0.20, 0.035)):
        puffy_cloud(img, rng, cx * W, cy * H, w * W, h * H, '#f4b4c0', '#c07a9a', 0.85, 2 * s)
    fill_poly(img, [(0.02 * W, hy), (0.05 * W, hy - 0.012 * H), (0.11 * W, hy - 0.018 * H), (0.16 * W, hy - 0.006 * H), (0.18 * W, hy)], '#9a6a90', 0.8)
    fill_poly(img, [(0, hy), (W, hy), (W, H), (0, H)], vg(W, H, [(0.62, '#e0a8b4'), (0.75, '#7a74a8'), (1, '#242e5a')]))
    glow(img, sx, hy, 0.45 * W, '#ffd8b8', 0.5, ry=0.03 * H, gamma=1.3)
    col = poly_mask(img.size, [(sx - 0.02 * W, hy), (sx + 0.02 * W, hy), (sx + 0.14 * W, H), (sx - 0.14 * W, H)], blur=0.03 * W)
    paint(img, ImageChops.multiply(col, vmask(W, H, [(0.62, 1), (1, 0.2)])), '#ffd8b0', 0.4, mode='screen')
    d = ImageDraw.Draw(img, 'RGBA')
    for _ in range(900):
        t = rng.random() ** 1.4
        y = hy + (H - hy) * t
        spread = (0.02 + 0.14 * t) * W
        x = sx + rng.gauss(0, 0.5) * spread
        L = (0.004 + 0.03 * t) * W * rng.uniform(0.4, 1)
        a = 200 * math.exp(-((x - sx) / spread) ** 2) * rng.uniform(0.4, 1)
        d.line([(x - L / 2, y), (x + L / 2, y)], fill=(255, 236, 200, int(a)), width=max(1, int((1 + 2 * t) * s)))
    for _ in range(300):
        t = rng.random() ** 1.3
        y = hy + (H - hy) * t
        x = rng.uniform(0, W)
        L = (0.01 + 0.06 * t) * W
        c = (255, 220, 230, 40) if rng.random() < 0.5 else (30, 30, 70, 60)
        d.line([(x, y), (x + L, y)], fill=c, width=max(1, int((1 + t) * s)))
    birds(d, rng, 0.52 * W, 0.30 * H, 5, 0.010 * W, (60, 40, 80, 220), 0.05 * W)
    # headland
    rock = [(0.60 * W, 1.02 * H), (0.64 * W, 0.80 * H), (0.70 * W, 0.70 * H), (0.73 * W, 0.62 * H), (0.76 * W, 0.56 * H),
            (0.80 * W, 0.53 * H), (0.92 * W, 0.52 * H), (1.02 * W, 0.54 * H), (1.02 * W, 1.02 * H)]
    rp = jag_poly(rng, rock, 3, 0.006 * W)
    rm = poly_mask(img.size, rp)
    paint(img, rm, vg(W, H, [(0.52, '#3a2c50'), (1, '#140f24')]))
    rim = ImageChops.subtract(rm, shift(rm, int(0.006 * W), int(0.004 * H))).filter(ImageFilter.GaussianBlur(1.5 * s))
    paint(img, rim, '#ffb8a0', 0.6, mode='screen')
    d = ImageDraw.Draw(img, 'RGBA')
    for _ in range(25):
        x = rng.uniform(0.60, 0.78) * W
        y = rng.uniform(0.86, 1.0) * H
        d.line([(x, y), (x + rng.uniform(0.02, 0.06) * W, y)], fill=(255, 230, 240, 70), width=max(1, int(2 * s)))
    # keeper's house
    d.rectangle((0.90 * W, 0.47 * H, 0.97 * W, 0.53 * H), fill=(46, 36, 66, 255))
    d.polygon([(0.895 * W, 0.47 * H), (0.935 * W, 0.435 * H), (0.975 * W, 0.47 * H)], fill=(120, 50, 70, 255))
    d.rectangle((0.92 * W, 0.485 * H, 0.93 * W, 0.50 * H), fill=(255, 210, 140, 255))
    # lighthouse
    lx, base_y, top_y = 0.84 * W, 0.535 * H, 0.25 * H
    bw, tw = 0.026 * W, 0.017 * W
    body = [(lx - bw, base_y), (lx + bw, base_y), (lx + tw, top_y), (lx - tw, top_y)]
    bm = poly_mask(img.size, body)
    stripes = Image.new('RGB', img.size, C('#f2e4e4'))
    sd = ImageDraw.Draw(stripes)
    n = 5
    for i in range(n):
        if i % 2 == 0:
            y0 = top_y + (base_y - top_y) * i / n
            sd.rectangle((0, y0, W, y0 + (base_y - top_y) / n), fill=C('#c8384a'))
    paint(img, bm, stripes)
    shade = poly_mask(img.size, [(lx + bw * 0.15, base_y), (lx + bw, base_y), (lx + tw, top_y), (lx + tw * 0.15, top_y)])
    paint(img, shade, '#2a1a40', 0.35)
    d = ImageDraw.Draw(img, 'RGBA')
    d.rectangle((lx - tw * 1.5, top_y - 0.008 * H, lx + tw * 1.5, top_y), fill=(40, 26, 50, 255))
    d.rectangle((lx - tw * 0.9, top_y - 0.05 * H, lx + tw * 0.9, top_y - 0.008 * H), fill=(255, 236, 180, 255))
    for k in range(3):
        x = lx - tw * 0.9 + k * tw * 0.9
        d.line([(x, top_y - 0.05 * H), (x, top_y - 0.008 * H)], fill=(40, 26, 50, 255), width=max(1, int(2 * s)))
    d.chord((lx - tw * 1.1, top_y - 0.075 * H, lx + tw * 1.1, top_y - 0.03 * H), 180, 360, fill=(160, 40, 60, 255))
    lyy = top_y - 0.03 * H
    beam = poly_mask(img.size, [(lx, lyy - 0.006 * H), (0.40 * W, lyy - 0.07 * H), (0.42 * W, lyy + 0.03 * H), (lx, lyy + 0.006 * H)], blur=0.01 * W)
    beam = ImageChops.multiply(beam, Image.merge('L', [hg(W, H, [(0.40, '#000000'), (0.84, '#ffffff')]).split()[0]]))
    paint(img, beam, '#fff2c0', 0.35, mode='screen')
    glow(img, lx, lyy, 0.05 * W, '#fff4c8', 0.9, gamma=1.4)
    return img


SCENES = {
    'dusk': scene_dusk, 'neon': scene_neon, 'forest': scene_forest, 'ice': scene_ice, 'ember': scene_ember,
    'slate': scene_slate, 'gold': scene_gold, 'berry': scene_berry, 'arena': scene_arena, 'ocean': scene_ocean,
}


def render_scene(name, w, h, ss=2):
    rng = random.Random('scene:' + name)
    img = SCENES[name](w * ss, h * ss, rng)
    return vignette(img, 0.26)


# ========================================================== categories ==

def text_block(img, text, max_w, size, y_base):
    W, H = img.size
    while size > 20:
        font = ImageFont.truetype(FONT, size)
        if font.getlength(text) <= max_w:
            break
        size -= 2
    lines = [text]
    if font.getlength(text) > max_w and ' ' in text:
        words = text.split(' ')
        mid = len(words) // 2
        lines = [' '.join(words[:mid]), ' '.join(words[mid:])]
    lh = size * 1.08
    shadow = Image.new('L', img.size, 0)
    sd = ImageDraw.Draw(shadow)
    for i, line in enumerate(lines):
        y = y_base - (len(lines) - 1 - i) * lh
        sd.text((W / 2, y + size * 0.05), line, font=font, fill=255, anchor='ms')
    paint(img, shadow.filter(ImageFilter.GaussianBlur(size * 0.12)), '#000000', 0.6)
    d = ImageDraw.Draw(img)
    for i, line in enumerate(lines):
        y = y_base - (len(lines) - 1 - i) * lh
        d.text((W / 2, y), line, font=font, fill=(255, 255, 255), anchor='ms')


def cat_gta(W, H, rng):
    s = W / 285
    img = vg(W, H, [(0, '#2a1a5a'), (0.30, '#8a3a8a'), (0.50, '#f06a6a'), (0.62, '#ffb070')])
    glow(img, 0.5 * W, 0.46 * H, 0.9 * W, '#ff8a6a', 0.5, gamma=1.5)
    disc(img, 0.5 * W, 0.44 * H, 0.26 * W, '#fff0a0', '#ff6a8a')
    d = ImageDraw.Draw(img, 'RGBA')
    for k in range(5):
        y = 0.46 * H + k * 0.022 * H
        d.rectangle((0.2 * W, y, 0.8 * W, y + (2 + k) * s), fill=C('#d0507a'))
    base = 0.68 * H
    x = -5 * s
    while x < W:
        bw = rng.uniform(14, 34) * s
        bh = rng.uniform(0.06, 0.26) * H * (1.6 if abs(x / W - 0.6) < 0.12 else 1)
        d.rectangle((x, base - bh, x + bw, base + 2), fill=(42, 18, 64, 255))
        for yy in range(int(base - bh + 4 * s), int(base - 4 * s), int(7 * s)):
            for xx in range(int(x + 3 * s), int(x + bw - 4 * s), int(6 * s)):
                if rng.random() < 0.25:
                    d.rectangle((xx, yy, xx + 2 * s, yy + 3 * s), fill=(255, 200, 120, 200))
        x += bw + 1 * s
    fill_poly(img, [(0, base), (W, base), (W, H), (0, H)], vg(W, H, [(0.68, '#3a1a4a'), (1, '#120a1e')]))
    d = ImageDraw.Draw(img, 'RGBA')
    d.polygon([(0.46 * W, base), (0.54 * W, base), (0.9 * W, H), (0.1 * W, H)], fill=(30, 16, 40, 255))
    for k in range(6):
        y0 = base + (H - base) * (k / 6) ** 1.4
        y1 = base + (H - base) * ((k + 0.5) / 6) ** 1.4
        d.rectangle((0.5 * W - (1 + k) * s, y0, 0.5 * W + (1 + k) * s, y1), fill=(255, 200, 120, 220))

    def palm(x, y, h, lean):
        pts = quad_bez((x, y), (x + lean * 0.2, y - h * 0.5), (x + lean, y - h), 14)
        for i, (a, b) in enumerate(zip(pts, pts[1:])):
            d.line([a, b], fill=(20, 8, 26, 255), width=int((9 - i * 0.35) * s))
        tx, ty = pts[-1]
        for k in range(9):
            ang = -math.pi + k * math.pi / 8 + rng.uniform(-0.1, 0.1)
            L = h * rng.uniform(0.32, 0.45)
            fr = quad_bez((tx, ty), (tx + math.cos(ang) * L * 0.6, ty + math.sin(ang) * L * 0.6 - L * 0.25),
                          (tx + math.cos(ang) * L, ty + math.sin(ang) * L + L * 0.25), 10)
            for j, (a, b) in enumerate(zip(fr, fr[1:])):
                d.line([a, b], fill=(20, 8, 26, 255), width=max(1, int((7 - j * 0.6) * s)))
    palm(0.12 * W, 0.80 * H, 0.50 * H, 0.10 * W)
    palm(0.90 * W, 0.84 * H, 0.42 * H, -0.08 * W)
    return img


def cat_chat(W, H, rng):
    s = W / 285
    img = vg(W, H, [(0, '#0f6a6a'), (0.55, '#2a3a8a'), (1, '#3a1a5a')])
    glow(img, 0.3 * W, 0.25 * H, 0.8 * W, '#3ae0b0', 0.4, gamma=1.5)
    d = ImageDraw.Draw(img, 'RGBA')

    def bubble(x0, y0, x1, y1, col, tail_left, lines):
        r = 18 * s
        d.rounded_rectangle((x0 + 4 * s, y0 + 6 * s, x1 + 4 * s, y1 + 6 * s), radius=r, fill=(0, 0, 0, 60))
        d.rounded_rectangle((x0, y0, x1, y1), radius=r, fill=C(col))
        if tail_left:
            d.polygon([(x0 + 22 * s, y1 - 2), (x0 + 6 * s, y1 + 20 * s), (x0 + 44 * s, y1 - 2)], fill=C(col))
        else:
            d.polygon([(x1 - 22 * s, y1 - 2), (x1 - 6 * s, y1 + 20 * s), (x1 - 44 * s, y1 - 2)], fill=C(col))
        for i, frac in enumerate(lines):
            y = y0 + 18 * s + i * 16 * s
            d.rounded_rectangle((x0 + 16 * s, y, x0 + 16 * s + (x1 - x0 - 32 * s) * frac, y + 8 * s), radius=4 * s, fill=(30, 30, 60, 90))
    bubble(0.08 * W, 0.10 * H, 0.70 * W, 0.27 * H, '#ffffff', True, [1.0, 0.7, 0.85])
    bubble(0.32 * W, 0.34 * H, 0.92 * W, 0.47 * H, '#ffd25a', False, [0.9, 0.55])
    x0, y0, x1, y1 = 0.12 * W, 0.53 * H, 0.52 * W, 0.64 * H
    d.rounded_rectangle((x0, y0, x1, y1), radius=18 * s, fill=C('#ff6aa8'))
    d.polygon([(x0 + 22 * s, y1 - 2), (x0 + 6 * s, y1 + 18 * s), (x0 + 44 * s, y1 - 2)], fill=C('#ff6aa8'))
    for k in range(3):
        cx = x0 + (x1 - x0) * (0.3 + 0.2 * k)
        d.ellipse((cx - 6 * s, (y0 + y1) / 2 - 6 * s, cx + 6 * s, (y0 + y1) / 2 + 6 * s), fill=(255, 255, 255, 255))
    for (x, y, sz, c) in ((0.80 * W, 0.60 * H, 22, '#ff4a6a'), (0.88 * W, 0.53 * H, 14, '#ff8aa8'), (0.68 * W, 0.66 * H, 12, '#ffd25a')):
        d.polygon(heart_poly(x, y, sz * s), fill=C(c))
    return img


def cat_cs(W, H, rng):
    s = W / 285
    img = vg(W, H, [(0, '#1c232a'), (0.6, '#2a2a22'), (1, '#121416')])
    glow(img, 0.7 * W, 0.2 * H, 0.9 * W, '#f0a030', 0.35, gamma=1.6)
    d = ImageDraw.Draw(img, 'RGBA')
    g = 19 * s
    x = 0
    while x < W:
        d.line([(x, 0), (x, H)], fill=(255, 255, 255, 14), width=1)
        x += g
    y = 0
    while y < H:
        d.line([(0, y), (W, y)], fill=(255, 255, 255, 14), width=1)
        y += g
    for (a, b, c2, e) in ((0.08, 0.08, 0.42, 0.30), (0.55, 0.12, 0.92, 0.24), (0.60, 0.36, 0.86, 0.62), (0.10, 0.44, 0.36, 0.58)):
        d.rectangle((a * W, b * H, c2 * W, e * H), fill=(60, 66, 60, 160), outline=(170, 180, 160, 140), width=max(1, int(2 * s)))
    path = [(0.2 * W, 0.72 * H), (0.2 * W, 0.36 * H), (0.5 * W, 0.36 * H), (0.5 * W, 0.18 * H), (0.74 * W, 0.18 * H)]
    for a, b in zip(path, path[1:]):
        L = math.hypot(b[0] - a[0], b[1] - a[1])
        n = int(L / (9 * s))
        for i in range(0, n, 2):
            p = (a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n)
            q = (a[0] + (b[0] - a[0]) * (i + 1) / n, a[1] + (b[1] - a[1]) * (i + 1) / n)
            d.line([p, q], fill=(240, 160, 48, 230), width=int(3 * s))
    cx, cy, r = 0.5 * W, 0.46 * H, 0.30 * W
    wedge = mask_of(img.size, lambda q: q.pieslice((cx - r, cy - r, cx + r, cy + r), -90, -30, fill=255), 4 * s)
    paint(img, wedge, '#f0a030', 0.25, mode='screen')
    d = ImageDraw.Draw(img, 'RGBA')
    d.ellipse((cx - r, cy - r, cx + r, cy + r), outline=(240, 160, 48, 255), width=int(4 * s))
    d.ellipse((cx - r * 0.55, cy - r * 0.55, cx + r * 0.55, cy + r * 0.55), outline=(240, 160, 48, 150), width=int(2 * s))
    for ang in range(4):
        a = ang * math.pi / 2
        p0 = (cx + math.cos(a) * r * 0.25, cy + math.sin(a) * r * 0.25)
        p1 = (cx + math.cos(a) * r * 1.15, cy + math.sin(a) * r * 1.15)
        d.line([p0, p1], fill=(255, 255, 255, 235), width=int(4 * s))
    d.ellipse((cx - 4 * s, cy - 4 * s, cx + 4 * s, cy + 4 * s), fill=(255, 80, 60, 255))
    for k in range(6):
        x = -0.1 * W + k * 16 * s
        d.polygon([(x, 0), (x + 8 * s, 0), (x + 8 * s - 40 * s, 40 * s), (x - 40 * s, 40 * s)], fill=(240, 160, 48, 200))
    return img


def cat_music(W, H, rng):
    s = W / 285
    img = vg(W, H, [(0, '#2a0f5a'), (0.6, '#3a2aa8'), (1, '#1a1040')])
    glow(img, 0.2 * W, 0.7 * H, 0.8 * W, '#ff4fb0', 0.4, gamma=1.5)
    d = ImageDraw.Draw(img, 'RGBA')
    cx, cy, r = 0.78 * W, 0.20 * H, 0.52 * W
    d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=(16, 12, 26, 255))
    rr = r * 0.95
    while rr > r * 0.4:
        d.ellipse((cx - rr, cy - rr, cx + rr, cy + rr), outline=(70, 60, 100, 120), width=1)
        rr -= 4 * s
    d.ellipse((cx - r * 0.33, cy - r * 0.33, cx + r * 0.33, cy + r * 0.33), fill=C('#ff5fa8'))
    d.ellipse((cx - 4 * s, cy - 4 * s, cx + 4 * s, cy + 4 * s), fill=(16, 12, 26, 255))
    d.arc((cx - r * 0.85, cy - r * 0.85, cx + r * 0.85, cy + r * 0.85), 120, 160, fill=(255, 255, 255, 90), width=int(5 * s))
    n = 11
    for i in range(n):
        x = 0.08 * W + i * (0.84 * W / n)
        h = (0.10 + 0.30 * abs(math.sin(i * 1.7 + 0.5)) * rng.uniform(0.6, 1)) * H
        c = ramp([(0, '#5ff0ff'), (0.5, '#b46bff'), (1, '#ff5fa8')], i / (n - 1))
        d.rounded_rectangle((x, 0.80 * H - h, x + 0.84 * W / n * 0.62, 0.80 * H), radius=4 * s, fill=c)
    nx, ny = 0.22 * W, 0.30 * H
    d.ellipse((nx - 18 * s, ny + 40 * s, nx + 8 * s, ny + 60 * s), fill=(255, 255, 255, 240))
    d.rectangle((nx + 3 * s, ny - 20 * s, nx + 8 * s, ny + 50 * s), fill=(255, 255, 255, 240))
    d.polygon([(nx + 8 * s, ny - 20 * s), (nx + 32 * s, ny - 4 * s), (nx + 32 * s, ny + 8 * s), (nx + 8 * s, ny - 6 * s)], fill=(255, 255, 255, 240))
    return img


def cat_art(W, H, rng):
    s = W / 285
    img = vg(W, H, [(0, '#1f3a4a'), (1, '#142030')])
    for c, y, a in (('#ff7a6a', 0.12, -0.25), ('#ffd25a', 0.26, 0.18), ('#4ac8b0', 0.40, -0.12), ('#b46bff', 0.55, 0.2)):
        pts = []
        for i in range(30):
            t = i / 29
            x = -0.1 * W + 1.2 * W * t
            pts.append((x, y * H + math.sin(t * 3 + a * 10) * 0.03 * H + a * (t - 0.5) * H * 0.3))
        stroke = mask_of(img.size, lambda q: q.line(pts, fill=255, width=int(30 * s), joint='curve'), 1)
        paint(img, stroke, c, 0.6)
    d = ImageDraw.Draw(img, 'RGBA')
    # palette
    pal = ellipse_poly(0.48 * W, 0.62 * H, 0.40 * W, 0.17 * H, -0.25, 60)
    fill_poly(img, pal, '#f1dcbc')
    d = ImageDraw.Draw(img, 'RGBA')
    d.ellipse((0.20 * W - 12 * s, 0.68 * H - 10 * s, 0.20 * W + 12 * s, 0.68 * H + 10 * s), fill=C('#142030'))
    for (x, y, c) in ((0.36, 0.56, '#ff5a5a'), (0.50, 0.52, '#ffd25a'), (0.64, 0.50, '#4ac8b0'), (0.74, 0.58, '#5a7aff'), (0.68, 0.67, '#b46bff'), (0.38, 0.69, '#2a2a3a')):
        rr = 13 * s
        d.ellipse((x * W - rr, y * H - rr, x * W + rr, y * H + rr), fill=C(c))
        d.ellipse((x * W - rr * 0.5, y * H - rr * 0.6, x * W - rr * 0.1, y * H - rr * 0.2), fill=(255, 255, 255, 120))
    bx, by = 0.86 * W, 0.40 * H
    d.line([(bx, by), (bx - 0.30 * W, by - 0.32 * H)], fill=(160, 90, 50, 255), width=int(10 * s))
    d.line([(bx, by), (bx + 0.05 * W, by + 0.055 * H)], fill=(200, 200, 210, 255), width=int(12 * s))
    d.polygon([(bx + 0.03 * W, by + 0.03 * H), (bx + 0.075 * W, by + 0.04 * H), (bx + 0.11 * W, by + 0.13 * H), (bx + 0.06 * W, by + 0.08 * H)], fill=C('#ff5a5a'))
    return img


def cat_valorant(W, H, rng):
    s = W / 285
    img = vg(W, H, [(0, '#0f1923'), (1, '#1a2632')])
    d = ImageDraw.Draw(img, 'RGBA')
    shards = [
        [(0.0, 0.10), (0.55, 0.0), (0.30, 0.42)],
        [(0.62, 0.05), (1.0, 0.0), (1.0, 0.36), (0.78, 0.50)],
        [(0.18, 0.50), (0.52, 0.30), (0.70, 0.62), (0.40, 0.74)],
        [(0.75, 0.55), (1.0, 0.48), (1.0, 0.78)],
        [(0.0, 0.58), (0.20, 0.66), (0.08, 0.86)],
    ]
    cols = ['#ff4655', '#c23a48', '#ff6a74', '#8a2a36', '#ff4655']
    for pts, c in zip(shards, cols):
        d.polygon([(x * W, y * H) for x, y in pts], fill=C(c))
    for k in range(4):
        x = (0.1 + 0.25 * k) * W
        d.line([(x, 0), (x - 0.4 * W, H)], fill=(236, 232, 225, 60), width=max(1, int(2 * s)))
    for i in range(6):
        for j in range(4):
            d.rectangle((0.66 * W + i * 12 * s, 0.82 * H + j * 12 * s, 0.66 * W + i * 12 * s + 4 * s, 0.82 * H + j * 12 * s + 4 * s), fill=(236, 232, 225, 120))
    glow(img, 0.45 * W, 0.45 * H, 0.5 * W, '#ff8a90', 0.35, gamma=1.6)
    d = ImageDraw.Draw(img, 'RGBA')
    d.line([(0.05 * W, 0.95 * H), (0.95 * W, 0.20 * H)], fill=(236, 232, 225, 230), width=int(3 * s))
    return img


def cat_irl(W, H, rng):
    s = W / 285
    img = Image.new('RGB', (W, H), C('#e4e9df'))
    d = ImageDraw.Draw(img, 'RGBA')
    d.polygon([(0, 0.62 * H), (0.3 * W, 0.55 * H), (0.6 * W, 0.66 * H), (W, 0.58 * H), (W, H), (0, H)], fill=C('#8ec6e6'))
    d.rounded_rectangle((0.08 * W, 0.08 * H, 0.42 * W, 0.30 * H), radius=12 * s, fill=C('#b6dca0'))
    for _ in range(40):
        x, y = rng.uniform(0, W), rng.uniform(0, 0.6 * H)
        bw, bh = rng.uniform(12, 30) * s, rng.uniform(10, 22) * s
        d.rounded_rectangle((x, y, x + bw, y + bh), radius=3 * s, fill=C(rng.choice(['#d6d0c4', '#cfc6b8', '#ddd7cb'])))
    for y in (0.18, 0.40):
        d.line([(0, y * H), (W, y * H + 0.03 * H)], fill=(255, 255, 255, 255), width=int(9 * s))
    for x in (0.25, 0.62):
        d.line([(x * W, 0), (x * W - 0.05 * W, 0.62 * H)], fill=(255, 255, 255, 255), width=int(9 * s))
    d.line([(0, 0.55 * H), (W, 0.05 * H)], fill=(255, 210, 120, 255), width=int(11 * s))
    route = quad_bez((0.10 * W, 0.52 * H), (0.30 * W, 0.20 * H), (0.58 * W, 0.34 * H), 30)
    for i in range(0, len(route) - 1, 2):
        d.line([route[i], route[i + 1]], fill=(90, 110, 255, 255), width=int(5 * s))
    px, py = 0.60 * W, 0.34 * H
    d.ellipse((px - 22 * s, py - 6 * s, px + 22 * s, py + 6 * s), fill=(0, 0, 0, 50))
    pin = [(px, py)]
    for i in range(31):
        a = math.pi * (0.78 - 1.56 * i / 30) - math.pi / 2
        pin.append((px + 30 * s * math.cos(a + math.pi), py - 62 * s + 30 * s * math.sin(a + math.pi)))
    d.polygon(pin, fill=C('#ff4a5a'))
    d.ellipse((px - 11 * s, py - 73 * s, px + 11 * s, py - 51 * s), fill=(255, 255, 255, 255))
    return img


def cat_minecraft(W, H, rng):
    b = W / 15
    img = Image.new('RGB', (W, H))
    d = ImageDraw.Draw(img)
    rows = int(math.ceil(H / b))
    sky = ['#5a9cff', '#6aa8ff', '#7ab4ff', '#8cc0ff', '#9ecbff', '#b0d6ff']
    for r in range(rows):
        d.rectangle((0, r * b, W, (r + 1) * b), fill=C(sky[min(len(sky) - 1, r // 2)]))
    d.rectangle((11 * b, 1 * b, 13 * b, 3 * b), fill=C('#fff4a0'))
    d.rectangle((11.25 * b, 1.25 * b, 12.75 * b, 2.75 * b), fill=C('#ffffff'))
    for (cx, cy, w) in ((1, 2, 4), (5, 4, 3), (8, 1, 3)):
        d.rectangle((cx * b, cy * b, (cx + w) * b, (cy + 1) * b), fill=C('#f4f8ff'))
        d.rectangle(((cx + 1) * b, (cy - 0.5) * b, (cx + w - 1) * b, cy * b), fill=C('#f4f8ff'))
    hgt = []
    hcur = 9
    for c in range(15):
        hcur = max(7, min(11, hcur + rng.choice([-1, 0, 0, 1])))
        hgt.append(hcur)
    water = 10
    for c, top in enumerate(hgt):
        for r in range(top, rows + 1):
            if r == top:
                col = '#5cb83a'
            elif r < top + 3:
                col = '#8a5a34'
            else:
                col = '#7a7a80'
            x0, y0 = c * b, r * b
            d.rectangle((x0, y0, x0 + b, y0 + b), fill=C(col))
            if r == top:
                d.rectangle((x0, y0, x0 + b, y0 + b * 0.25), fill=C('#76d050'))
            for _ in range(3):
                sx, sy = rng.randint(0, 3), rng.randint(0, 3)
                shade = mix(col, '#000000', 0.18) if rng.random() < 0.7 else mix(col, '#ffffff', 0.15)
                d.rectangle((x0 + sx * b / 4, y0 + sy * b / 4, x0 + (sx + 1) * b / 4, y0 + (sy + 1) * b / 4), fill=shade)
            if r > top + 3 and rng.random() < 0.08:
                d.rectangle((x0 + b * 0.25, y0 + b * 0.25, x0 + b * 0.5, y0 + b * 0.5), fill=C('#5ae0ff'))
        for r in range(water, top):
            d.rectangle((c * b, r * b, (c + 1) * b, (r + 1) * b), fill=C('#3a6ad8'))
    for tc in (3, 10):
        top = hgt[tc]
        for r in range(top - 4, top):
            d.rectangle((tc * b, r * b, (tc + 1) * b, (r + 1) * b), fill=C('#7a5230'))
        for (dc, dr) in [(-1, -6), (0, -6), (1, -6), (-1, -5), (0, -5), (1, -5), (0, -7), (-2, -5), (2, -5)]:
            c2, r2 = tc + dc, top + dr
            d.rectangle((c2 * b, r2 * b, (c2 + 1) * b, (r2 + 1) * b), fill=C('#3a9a3a' if (dc + dr) % 2 else '#2f8a30'))
    return img


def cat_travel(W, H, rng):
    s = W / 285
    img = vg(W, H, [(0, '#2a8aa8'), (0.5, '#8cd0d8'), (0.75, '#ffe0b0')])
    glow(img, 0.7 * W, 0.62 * H, 0.6 * W, '#fff0c0', 0.6, gamma=1.5)
    for (cx, cy, w, h) in ((0.25, 0.18, 0.5, 0.05), (0.75, 0.40, 0.5, 0.045)):
        puffy_cloud(img, rng, cx * W, cy * H, w * W, h * H, '#ffffff', '#d8eef2', 0.9, 2 * s)
    m1 = ridge(rng, W, lambda u: 0.70 * H, 0.14 * H, 6, 0.5)
    fill_poly(img, m1 + [(W, H), (0, H)], vg(W, H, [(0.56, '#5aa0b0'), (0.8, '#3a7a90')]))
    m2 = ridge(rng, W, lambda u: 0.80 * H, 0.08 * H, 6, 0.5)
    fill_poly(img, m2 + [(W, H), (0, H)], vg(W, H, [(0.70, '#2a6070'), (1, '#173a48')]))
    d = ImageDraw.Draw(img, 'RGBA')
    path = quad_bez((0.05 * W, 0.62 * H), (0.40 * W, 0.05 * H), (0.82 * W, 0.20 * H), 40)
    for i in range(0, len(path) - 1, 2):
        d.line([path[i], path[i + 1]], fill=(255, 255, 255, 220), width=int(3 * s))

    def balloon(cx, cy, r, cols):
        pts = []
        for i in range(40):
            a = 2 * math.pi * i / 40
            y = math.sin(a)
            k = 1.0 if y < 0 else 1 - 0.45 * y
            pts.append((cx + r * math.cos(a) * k, cy + r * 1.1 * y))
        m = poly_mask(img.size, pts)
        st = Image.new('RGB', img.size, C(cols[0]))
        sd = ImageDraw.Draw(st)
        for k in range(-3, 4):
            if k % 2:
                sd.ellipse((cx - r * abs(k) / 3.2, cy - r * 1.1, cx + r * abs(k) / 3.2, cy + r * 1.1), fill=C(cols[1]))
        sd.ellipse((cx - r * 0.3, cy - r * 1.1, cx + r * 0.3, cy + r * 1.1), fill=C(cols[0]))
        paint(img, m, st)
        dd = ImageDraw.Draw(img, 'RGBA')
        dd.line([(cx - r * 0.5, cy + r * 0.95), (cx - r * 0.25, cy + r * 1.4)], fill=(60, 40, 30, 255), width=max(1, int(r * 0.04)))
        dd.line([(cx + r * 0.5, cy + r * 0.95), (cx + r * 0.25, cy + r * 1.4)], fill=(60, 40, 30, 255), width=max(1, int(r * 0.04)))
        dd.rectangle((cx - r * 0.28, cy + r * 1.4, cx + r * 0.28, cy + r * 1.65), fill=(140, 90, 50, 255))
        dd.ellipse((cx - r * 0.6, cy - r * 0.8, cx - r * 0.25, cy - r * 0.2), fill=(255, 255, 255, 50))
    balloon(0.30 * W, 0.42 * H, 0.15 * W, ('#ff5a5a', '#ffd25a'))
    balloon(0.72 * W, 0.56 * H, 0.09 * W, ('#5a7aff', '#ffffff'))
    balloon(0.86 * W, 0.30 * H, 0.055 * W, ('#ff8a3a', '#ffe0a0'))
    pl = [(-14, 0), (8, 0), (14, -2), (8, -4), (-2, -4), (-8, -13), (-12, -13), (-7, -4), (-12, -4), (-15, -9), (-17, -9), (-15, -2)]
    ax, ay = path[-1]
    d = ImageDraw.Draw(img, 'RGBA')
    d.polygon([(ax + x * 1.3 * s, ay + y * 1.3 * s + 4 * s) for x, y in pl], fill=(255, 255, 255, 255))
    return img


CATEGORIES = [
    ('gta-v', 'GTA V', cat_gta), ('just-chatting', 'Just Chatting', cat_chat),
    ('counter-strike-2', 'Counter-Strike 2', cat_cs), ('music', 'Music', cat_music), ('art', 'Art', cat_art),
    ('valorant', 'Valorant', cat_valorant), ('irl', 'IRL', cat_irl), ('minecraft', 'Minecraft', cat_minecraft),
    ('travel', 'Travel', cat_travel),
]


def make_category(slug, name, fn):
    W, H = 570, 760
    rng = random.Random('category:' + slug)
    img = fn(W, H, rng)
    shade = vmask(W, H, [(0, 0), (0.58, 0), (0.80, 0.55), (1, 0.85)])
    paint(img, shade, '#08060e')
    text_block(img, name, W - 56, 64, H - 0.07 * H)
    img = vignette(img, 0.18)
    return img.resize((285, 380), LANCZOS)


# ============================================================= avatars ==

MONO = {
    'kaanplays': ('K', '#2f9e5a', '#1f7a44'), 'miradraws': ('M', '#e0567a', '#b23a62'), 'tobi': ('T', '#f08a24', '#d0601a'),
    'demo_user': ('D', '#5a6cf0', '#3a48c0'), 'deniz_k': ('DK', '#0f8fa8', '#0a6a82'), 'arda': ('A', '#8a4fd8', '#6a32b0'),
    'cem': ('C', '#d84a3a', '#b02e2a'), 'eda': ('E', '#c94fb0', '#a03290'), 'quietkeys': ('QK', '#46607a', '#2e445c'),
}

AV_ORDER = ['kaanplays', 'nightowl', 'pixelrun', 'miradraws', 'solace', 'tobi', 'vexa', 'demo_user', 'deniz_k', 'rook',
            'arda', 'luna', 'cem', 'nox', 'eda', 'kyro', 'emberfox', 'quietkeys', 'northstar', 'lumen']


def av_bg(S, c1, c2, rng):
    img = vg(S, S, [(0, c1), (1, c2)])
    d = ImageDraw.Draw(img, 'RGBA')
    cx, cy = rng.choice([(0.85, 0.15), (0.15, 0.85), (0.9, 0.85), (0.1, 0.1)])
    r = S * rng.uniform(0.35, 0.5)
    d.ellipse((cx * S - r, cy * S - r, cx * S + r, cy * S + r), fill=(255, 255, 255, 22))
    return img


def eye_pair(d, S, cx, cy, gap, r, col=(30, 22, 40, 255), shine=True):
    for x in (cx - gap, cx + gap):
        d.ellipse((x - r, cy - r * 1.15, x + r, cy + r * 1.15), fill=col)
        if shine:
            d.ellipse((x - r * 0.15, cy - r * 0.75, x + r * 0.45, cy - r * 0.15), fill=(255, 255, 255, 230))


def smile(d, cx, cy, w, width, col=(30, 22, 40, 255)):
    d.arc((cx - w, cy - w * 0.7, cx + w, cy + w * 0.7), 20, 160, fill=col, width=width)


def blush(d, cx, cy, gap, r):
    for x in (cx - gap, cx + gap):
        d.ellipse((x - r, cy - r * 0.6, x + r, cy + r * 0.6), fill=(255, 110, 150, 120))


def make_avatar(slug):
    S = 512
    rng = random.Random('avatar:' + slug)
    if slug in MONO:
        letters, c1, c2 = MONO[slug]
        img = av_bg(S, c1, c2, rng)
        size = int(S * (0.50 if len(letters) == 1 else 0.38))
        font = ImageFont.truetype(FONT, size)
        d = ImageDraw.Draw(img)
        bb = d.textbbox((0, 0), letters, font=font, anchor='lt')
        x = (S - (bb[2] - bb[0])) / 2 - bb[0]
        y = (S - (bb[3] - bb[1])) / 2 - bb[1]
        sh = Image.new('L', img.size, 0)
        ImageDraw.Draw(sh).text((x, y + S * 0.015), letters, font=font, fill=255, anchor='lt')
        paint(img, sh.filter(ImageFilter.GaussianBlur(S * 0.02)), '#000000', 0.35)
        ImageDraw.Draw(img).text((x, y), letters, font=font, fill=(255, 255, 255), anchor='lt')
        return img.resize((256, 256), LANCZOS).convert('RGBA')

    c = S / 2
    ink = (30, 22, 40, 255)
    if slug == 'nightowl':
        img = av_bg(S, '#22336a', '#121c44', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        d.ellipse((380, 50, 450, 120), fill=(255, 236, 170, 255))
        d.ellipse((400, 40, 470, 110), fill=C('#1f2f63'))
        d.polygon([(150, 150), (175, 70), (230, 140)], fill=C('#b0804a'))
        d.polygon([(362, 150), (337, 70), (282, 140)], fill=C('#b0804a'))
        d.ellipse((110, 110, 402, 480), fill=C('#c8965a'))
        d.ellipse((90, 230, 190, 430), fill=C('#9a6a3a'))
        d.ellipse((322, 230, 422, 430), fill=C('#9a6a3a'))
        d.ellipse((170, 270, 342, 470), fill=C('#f0d2a0'))
        for x in (196, 316):
            d.ellipse((x - 64, 190, x + 64, 318), fill=C('#fff8ec'))
            d.ellipse((x - 32, 222, x + 32, 286), fill=ink)
            d.ellipse((x - 12, 230, x + 6, 248), fill=(255, 255, 255, 255))
        d.polygon([(236, 300), (276, 300), (256, 338)], fill=C('#ff9a3a'))
        for k in range(3):
            y = 360 + k * 30
            d.arc((226 - 10 * (k % 2), y - 12, 256 - 10 * (k % 2), y + 12), 20, 160, fill=C('#c8965a'), width=5)
            d.arc((256 + 10 * (k % 2), y - 12, 286 + 10 * (k % 2), y + 12), 20, 160, fill=C('#c8965a'), width=5)
    elif slug == 'pixelrun':
        img = av_bg(S, '#1fb5a0', '#14806f', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        grid = ["..XXXX..", ".XXXXXX.", "XXOXXOXX", "XXOXXOXX", "XXXXXXXX", "XXXHHXXX", ".XXXXXX.", ".X....X.", "XX....XX"]
        p = 40
        ox, oy = c - 4 * p + 20, c - 4.5 * p
        for r, row in enumerate(grid):
            for k, ch in enumerate(row):
                if ch == '.':
                    continue
                col = {'X': '#fff3d6' if r < 5 else '#ffd88a', 'O': '#1d2238', 'H': '#ff7a8a'}[ch]
                d.rectangle((ox + k * p, oy + r * p, ox + (k + 1) * p - 2, oy + (r + 1) * p - 2), fill=C(col))
        for k, y in enumerate((oy + 2.2 * p, oy + 4.2 * p, oy + 6.2 * p)):
            d.rectangle((ox - (2.6 - 0.5 * k) * p, y, ox - (1.0 + 0.0 * k) * p, y + p * 0.4), fill=(255, 255, 255, 140))
    elif slug == 'solace':
        img = av_bg(S, '#8ac2f0', '#5a96d8', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        d.ellipse((140, 300, 380, 360), fill=(40, 70, 140, 50))
        for (x, y, r) in ((180, 270, 85), (270, 220, 115), (350, 270, 80), (130, 300, 55), (400, 305, 50)):
            d.ellipse((x - r, y - r, x + r, y + r), fill=C('#ffffff'))
        d.rounded_rectangle((85, 260, 440, 345), radius=42, fill=C('#ffffff'))
        for x in (215, 305):
            d.arc((x - 26, 230, x + 26, 270), 200, 340, fill=ink, width=10)
        d.arc((235, 255, 285, 300), 20, 160, fill=ink, width=9)
        blush(d, 260, 280, 85, 24)
    elif slug == 'vexa':
        img = av_bg(S, '#8a5ae6', '#5a2fb0', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        d.polygon([(118, 230), (140, 70), (240, 160)], fill=C('#2a1f3a'))
        d.polygon([(394, 230), (372, 70), (272, 160)], fill=C('#2a1f3a'))
        d.polygon([(140, 200), (152, 110), (210, 165)], fill=C('#ff8ab0'))
        d.polygon([(372, 200), (360, 110), (302, 165)], fill=C('#ff8ab0'))
        d.ellipse((96, 130, 416, 430), fill=C('#2a1f3a'))
        for x in (196, 316):
            d.ellipse((x - 42, 240, x + 42, 300), fill=C('#a6ff6a'))
            d.ellipse((x - 9, 242, x + 9, 298), fill=ink)
            d.ellipse((x + 10, 250, x + 22, 262), fill=(255, 255, 255, 220))
        d.polygon([(240, 330), (272, 330), (256, 348)], fill=C('#ff8ab0'))
        d.arc((222, 332, 258, 372), 20, 150, fill=(255, 255, 255, 200), width=5)
        d.arc((254, 332, 290, 372), 30, 160, fill=(255, 255, 255, 200), width=5)
        for y, dy in ((335, -10), (350, 0), (365, 10)):
            d.line([(170, y), (60, y + dy)], fill=(255, 255, 255, 150), width=4)
            d.line([(342, y), (452, y + dy)], fill=(255, 255, 255, 150), width=4)
    elif slug == 'rook':
        img = av_bg(S, '#2a8a6e', '#1a5f4c', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        col = C('#f4efe2')
        d.ellipse((140, 420, 372, 456), fill=(0, 0, 0, 50))
        d.rounded_rectangle((140, 390, 372, 440), radius=14, fill=col)
        d.polygon([(185, 390), (327, 390), (310, 200), (202, 200)], fill=col)
        d.rounded_rectangle((165, 175, 347, 215), radius=10, fill=col)
        for x in (165, 233, 301):
            d.rounded_rectangle((x, 110, x + 46, 190), radius=8, fill=col)
        d.polygon([(256, 390), (327, 390), (310, 200), (256, 200)], fill=(0, 0, 0, 25))
        eye_pair(d, S, 256, 270, 30, 13)
        smile(d, 256, 300, 22, 7)
    elif slug == 'luna':
        img = av_bg(S, '#34338a', '#1e1d5a', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        for _ in range(14):
            x, y = rng.uniform(30, 480), rng.uniform(30, 480)
            r = rng.uniform(3, 7)
            d.ellipse((x - r, y - r, x + r, y + r), fill=(255, 255, 255, 180))
        m1 = mask_of((S, S), lambda q: q.ellipse((96, 86, 416, 406), fill=255))
        m2 = mask_of((S, S), lambda q: q.ellipse((200, 40, 470, 330), fill=255))
        paint(img, ImageChops.subtract(m1, m2), vg(S, S, [(0.2, '#fff2b0'), (0.8, '#ffd36a')]))
        d = ImageDraw.Draw(img, 'RGBA')
        d.arc((150, 260, 196, 296), 200, 340, fill=ink, width=9)
        blush(d, 190, 315, 0, 22)
        d.arc((205, 318, 250, 352), 20, 160, fill=ink, width=8)
    elif slug == 'nox':
        img = av_bg(S, '#4a2a74', '#2a1648', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        pts = [(c + 140 * math.cos(a), 230 + 140 * math.sin(a)) for a in (math.pi + math.pi * i / 30 for i in range(31))]
        for i in range(41):
            t = i / 40
            x = c + 140 - 280 * t
            pts.append((x, 420 + 22 * math.cos(t * 2 * math.pi * 3)))
        d.ellipse((150, 440, 362, 476), fill=(0, 0, 0, 60))
        d.polygon(pts, fill=C('#f2ecff'))
        d.ellipse((196, 220, 238, 278), fill=ink)
        d.ellipse((274, 220, 316, 278), fill=ink)
        d.ellipse((242, 300, 270, 336), fill=ink)
        blush(d, 256, 300, 95, 20)
    elif slug == 'kyro':
        img = av_bg(S, '#2ab0e6', '#1678b0', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        d.line([(256, 140), (256, 80)], fill=C('#d4dce8'), width=10)
        d.ellipse((236, 56, 276, 96), fill=C('#ff5a6a'))
        d.rounded_rectangle((70, 230, 120, 330), radius=14, fill=C('#b8c4d4'))
        d.rounded_rectangle((392, 230, 442, 330), radius=14, fill=C('#b8c4d4'))
        d.rounded_rectangle((110, 140, 402, 420), radius=60, fill=C('#eef3f9'))
        d.rounded_rectangle((256, 140, 402, 420), radius=60, fill=(0, 0, 0, 18))
        d.rounded_rectangle((150, 200, 362, 320), radius=34, fill=C('#1d2440'))
        for x in (200, 312):
            g = Image.new('L', (S, S), 0)
            ImageDraw.Draw(g).rounded_rectangle((x - 24, 240, x + 24, 280), radius=18, fill=255)
            paint(img, g.filter(ImageFilter.GaussianBlur(10)), '#5ff0ff', 1.0, mode='screen')
            ImageDraw.Draw(img).rounded_rectangle((x - 20, 244, x + 20, 276), radius=16, fill=C('#bffaff'))
        d = ImageDraw.Draw(img, 'RGBA')
        for k in range(5):
            x = 206 + k * 25
            d.rounded_rectangle((x, 350, x + 15, 380), radius=5, fill=C('#9aa8bc'))
    elif slug == 'emberfox':
        img = av_bg(S, '#22585c', '#143a3e', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        head = [(110, 80), (200, 175), (312, 175), (402, 80), (420, 250), (380, 330), (256, 440), (132, 330), (92, 250)]
        d.polygon(head, fill=C('#ff7a2a'))
        d.polygon([(130, 120), (190, 180), (150, 200)], fill=C('#c4501a'))
        d.polygon([(382, 120), (322, 180), (362, 200)], fill=C('#c4501a'))
        d.polygon([(92, 250), (200, 300), (256, 440), (132, 330)], fill=C('#fff3e6'))
        d.polygon([(420, 250), (312, 300), (256, 440), (380, 330)], fill=C('#fff3e6'))
        d.polygon([(256, 200), (300, 260), (256, 440), (212, 260)], fill=C('#ff7a2a'))
        d.ellipse((232, 400, 280, 436), fill=ink)
        for x in (190, 322):
            d.arc((x - 30, 250, x + 30, 290), 200, 340, fill=ink, width=11)
    elif slug == 'northstar':
        img = av_bg(S, '#1c2c5e', '#0e1838', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        for _ in range(18):
            x, y = rng.uniform(20, 490), rng.uniform(20, 490)
            r = rng.uniform(2, 5)
            d.ellipse((x - r, y - r, x + r, y + r), fill=(255, 255, 255, 150))
        glow(img, c, 270, 230, '#ffd34d', 0.4, gamma=1.6)
        d = ImageDraw.Draw(img, 'RGBA')
        d.polygon(star_poly(c, 275, 210, 95), fill=C('#ffd34d'))
        d.polygon(star_poly(c, 275, 210, 95)[4:7] + [(c, 275)], fill=(255, 150, 40, 60))
        eye_pair(d, S, c, 270, 36, 15)
        smile(d, c, 300, 26, 8)
        blush(d, c, 305, 70, 16)
    elif slug == 'lumen':
        img = av_bg(S, '#ff8a5c', '#ff5a7a', rng)
        d = ImageDraw.Draw(img, 'RGBA')
        for k in range(12):
            a = k * math.pi / 6
            p = [(c + 150 * math.cos(a - 0.14), c + 150 * math.sin(a - 0.14)), (c + 215 * math.cos(a), c + 215 * math.sin(a)),
                 (c + 150 * math.cos(a + 0.14), c + 150 * math.sin(a + 0.14))]
            d.polygon(p, fill=C('#fff1b8'))
        d.ellipse((c - 140, c - 140, c + 140, c + 140), fill=C('#ffe27a'))
        for x in (c - 50, c + 50):
            d.arc((x - 26, c - 40, x + 26, c), 200, 340, fill=ink, width=10)
        d.chord((c - 46, c + 10, c + 46, c + 80), 0, 180, fill=ink)
        d.chord((c - 26, c + 50, c + 26, c + 80), 180, 360, fill=C('#ff6a7a'))
        blush(d, c, c + 20, 90, 22)
    else:
        raise ValueError(slug)
    return img.resize((256, 256), LANCZOS).convert('RGBA')


# ============================================================== emotes ==

class Comp:
    """ImageDraw stand-in for RGBA canvases: every shape is alpha-blended over what is there
    (plain ImageDraw would overwrite the alpha channel with the fill's alpha)."""

    def __init__(self, img):
        self.img = img

    def __getattr__(self, name):
        def call(*a, **k):
            layer = Image.new('RGBA', self.img.size, (0, 0, 0, 0))
            getattr(ImageDraw.Draw(layer), name)(*a, **k)
            self.img.alpha_composite(layer)
        return call


def outline(layer, px, color=(43, 26, 14)):
    a = layer.split()[3]
    k = a
    while px > 0:
        step = min(px, 2)
        k = k.filter(ImageFilter.MaxFilter(2 * step + 1))
        px -= step
    base = Image.new('RGBA', layer.size, C(color) + (0,))
    base.putalpha(k)
    return Image.alpha_composite(base, layer)


def face_base(S):
    img = Image.new('RGBA', (S, S), (0, 0, 0, 0))
    R = S * 0.42
    c = S / 2
    m = mask_of((S, S), lambda q: q.ellipse((c - R, c - R, c + R, c + R), fill=255))
    g = vg(S, S, [(0.1, '#ffe36a'), (0.9, '#ffab1f')]).convert('RGBA')
    img.paste(g, (0, 0), m)
    hl = mask_of((S, S), lambda q: q.ellipse((c - R * 0.62, c - R * 0.88, c + R * 0.05, c - R * 0.5), fill=255), S * 0.02)
    img.alpha_composite(Image.merge('RGBA', [Image.new('L', (S, S), 255)] * 3 + [scale_mask(hl, 0.35)]))
    d = Comp(img)
    return img, d, c, R


def tear(d, x, y, r, col=(80, 180, 255, 255)):
    d.ellipse((x - r, y - r, x + r, y + r), fill=col)
    d.polygon([(x - r * 0.95, y - r * 0.3), (x, y - r * 2.4), (x + r * 0.95, y - r * 0.3)], fill=col)


def make_emote(name):
    S = 448
    ink = (74, 40, 12, 255)
    if name in ('laugh', 'love', 'wow', 'sad', 'cool'):
        img, d, c, R = face_base(S)
        if name == 'laugh':
            for x in (c - R * 0.38, c + R * 0.38):
                d.line([(x - R * 0.2, c - R * 0.42), (x + R * 0.12, c - R * 0.28), (x - R * 0.2, c - R * 0.14)] if x < c else
                       [(x + R * 0.2, c - R * 0.42), (x - R * 0.12, c - R * 0.28), (x + R * 0.2, c - R * 0.14)], fill=ink, width=int(S * 0.04), joint='curve')
            d.chord((c - R * 0.6, c - R * 0.15, c + R * 0.6, c + R * 0.75), 0, 180, fill=ink)
            d.chord((c - R * 0.5, c - R * 0.15, c + R * 0.5, c + R * 0.2), 0, 180, fill=(255, 255, 255, 255))
            d.ellipse((c - R * 0.3, c + R * 0.35, c + R * 0.3, c + R * 0.75), fill=(255, 110, 130, 255))
            d.chord((c - R * 0.6, c - R * 0.15, c + R * 0.6, c + R * 0.75), 0, 180, outline=ink, width=int(S * 0.02))
            tear(d, c - R * 0.78, c - R * 0.05, R * 0.13)
            tear(d, c + R * 0.78, c - R * 0.05, R * 0.13)
        elif name == 'love':
            for x in (c - R * 0.38, c + R * 0.38):
                d.polygon(heart_poly(x, c - R * 0.22, R * 0.55), fill=C('#ff3b5c'))
                d.ellipse((x - R * 0.17, c - R * 0.36, x - R * 0.07, c - R * 0.26), fill=(255, 255, 255, 200))
            d.arc((c - R * 0.45, c - R * 0.05, c + R * 0.45, c + R * 0.55), 15, 165, fill=ink, width=int(S * 0.04))
            blush(d, c, c + R * 0.25, R * 0.65, R * 0.14)
        elif name == 'wow':
            for x in (c - R * 0.36, c + R * 0.36):
                d.ellipse((x - R * 0.12, c - R * 0.40, x + R * 0.12, c - R * 0.06), fill=ink)
                d.ellipse((x - R * 0.04, c - R * 0.34, x + R * 0.05, c - R * 0.24), fill=(255, 255, 255, 230))
                d.arc((x - R * 0.2, c - R * 0.72, x + R * 0.2, c - R * 0.42), 200, 340, fill=ink, width=int(S * 0.028))
            d.ellipse((c - R * 0.2, c + R * 0.18, c + R * 0.2, c + R * 0.66), fill=ink)
        elif name == 'sad':
            for side in (-1, 1):
                x = c + side * R * 0.36
                d.ellipse((x - R * 0.09, c - R * 0.25, x + R * 0.09, c - R * 0.02), fill=ink)
                d.line([(x - side * R * 0.22, c - R * 0.42), (x + side * R * 0.15, c - R * 0.55)], fill=ink, width=int(S * 0.03))
            d.arc((c - R * 0.36, c + R * 0.28, c + R * 0.36, c + R * 0.78), 205, 335, fill=ink, width=int(S * 0.04))
            tear(d, c + R * 0.42, c + R * 0.22, R * 0.14)
        elif name == 'cool':
            gl = (22, 24, 40, 255)
            for side in (-1, 1):
                x = c + side * R * 0.38
                d.rounded_rectangle((x - R * 0.34, c - R * 0.42, x + R * 0.34, c - R * 0.02), radius=R * 0.14, fill=gl)
                d.line([(x - R * 0.2, c - R * 0.32), (x - R * 0.05, c - R * 0.32)], fill=(255, 255, 255, 170), width=int(S * 0.018))
            d.rectangle((c - R * 0.1, c - R * 0.38, c + R * 0.1, c - R * 0.28), fill=gl)
            d.line([(c - R * 0.72, c - R * 0.36), (c - R * 0.92, c - R * 0.44)], fill=gl, width=int(S * 0.03))
            d.line([(c + R * 0.72, c - R * 0.36), (c + R * 0.92, c - R * 0.44)], fill=gl, width=int(S * 0.03))
            d.arc((c - R * 0.15, c + R * 0.05, c + R * 0.55, c + R * 0.55), 20, 120, fill=ink, width=int(S * 0.04))
    else:
        img = Image.new('RGBA', (S, S), (0, 0, 0, 0))
        d = Comp(img)
        c = S / 2
        if name == 'fire':
            def flame(cx, base, w, h, col, lean=0.0):
                r = w / 2
                pts = [(cx + r * math.cos(a), base - r + r * math.sin(a)) for a in (i * math.pi / 20 for i in range(21))]
                pts += quad_bez((cx - r, base - r), (cx - w * 0.6, base - h * 0.6), (cx + lean, base - h), 16)[1:]
                pts += quad_bez((cx + lean, base - h), (cx + w * 0.75, base - h * 0.45), (cx + r, base - r), 16)[1:]
                d.polygon(pts, fill=C(col))
            flame(c, S * 0.92, S * 0.62, S * 0.86, '#ff4a1f', S * 0.06)
            flame(c - S * 0.20, S * 0.86, S * 0.24, S * 0.48, '#ff4a1f', -S * 0.06)
            flame(c + S * 0.01, S * 0.90, S * 0.44, S * 0.62, '#ff9a1f', S * 0.04)
            flame(c + S * 0.02, S * 0.88, S * 0.24, S * 0.36, '#ffe14a', S * 0.01)
        elif name == 'gg':
            gold, dk = C('#ffcc33'), C('#e0951a')
            d.arc((S * 0.12, S * 0.18, S * 0.40, S * 0.50), 90, 270, fill=gold, width=int(S * 0.05))
            d.arc((S * 0.60, S * 0.18, S * 0.88, S * 0.50), 270, 90, fill=gold, width=int(S * 0.05))
            d.chord((S * 0.24, S * 0.02, S * 0.76, S * 0.68), 0, 180, fill=gold)
            d.rectangle((S * 0.24, S * 0.12, S * 0.76, S * 0.35), fill=gold)
            d.chord((S * 0.50, S * 0.02, S * 0.76, S * 0.68), 0, 90, fill=dk)
            d.polygon([(S * 0.44, S * 0.66), (S * 0.56, S * 0.66), (S * 0.60, S * 0.78), (S * 0.40, S * 0.78)], fill=dk)
            d.rounded_rectangle((S * 0.28, S * 0.78, S * 0.72, S * 0.90), radius=S * 0.03, fill=C('#8a5a2a'))
            d.rectangle((S * 0.38, S * 0.81, S * 0.62, S * 0.86), fill=gold)
            d.polygon(star_poly(S * 0.5, S * 0.33, S * 0.11, S * 0.045), fill=(255, 255, 240, 255))
            d.line([(S * 0.31, S * 0.16), (S * 0.33, S * 0.40)], fill=(255, 255, 255, 120), width=int(S * 0.025))
        elif name == 'heart':
            m = mask_of((S, S), lambda q: q.polygon(heart_poly(c, c + S * 0.03, S * 0.86), fill=255))
            img.paste(vg(S, S, [(0.1, '#ff6a8a'), (0.9, '#d81e46')]).convert('RGBA'), (0, 0), m)
            d = Comp(img)
            d.ellipse((S * 0.22, S * 0.22, S * 0.38, S * 0.36), fill=(255, 255, 255, 150))
        elif name == 'hype':
            rk = Image.new('RGBA', (S, S), (0, 0, 0, 0))
            q = Comp(rk)
            q.polygon([(c - S * 0.08, S * 0.70), (c, S * 0.95), (c + S * 0.08, S * 0.70)], fill=C('#ffb020'))
            q.polygon([(c - S * 0.04, S * 0.70), (c, S * 0.86), (c + S * 0.04, S * 0.70)], fill=C('#fff07a'))
            q.polygon([(c - S * 0.12, S * 0.52), (c - S * 0.24, S * 0.74), (c - S * 0.12, S * 0.70)], fill=C('#ff4a5a'))
            q.polygon([(c + S * 0.12, S * 0.52), (c + S * 0.24, S * 0.74), (c + S * 0.12, S * 0.70)], fill=C('#ff4a5a'))
            body = [(c, S * 0.06)] + [(c + S * 0.14 * math.sin(t * math.pi / 2) ** 0.6, S * 0.06 + S * 0.30 * t) for t in (i / 12 for i in range(1, 13))]
            body += [(c + S * 0.14, S * 0.72), (c - S * 0.14, S * 0.72)]
            body += [(c - S * 0.14 * math.sin(t * math.pi / 2) ** 0.6, S * 0.06 + S * 0.30 * t) for t in (i / 12 for i in range(12, 0, -1))]
            q.polygon(body, fill=C('#f2f2fa'))
            q.polygon([p for p in body if p[1] <= S * 0.20] + [(c - S * 0.105, S * 0.20)], fill=C('#ff4a5a'))
            q.rectangle((c + S * 0.04, S * 0.25, c + S * 0.14, S * 0.72), fill=(0, 0, 0, 25))
            q.ellipse((c - S * 0.075, S * 0.32, c + S * 0.075, S * 0.47), fill=C('#5a6a8a'))
            q.ellipse((c - S * 0.055, S * 0.34, c + S * 0.055, S * 0.45), fill=C('#4ac8ff'))
            q.ellipse((c - S * 0.035, S * 0.35, c, S * 0.385), fill=(255, 255, 255, 200))
            q.rectangle((c - S * 0.04, S * 0.72, c + S * 0.04, S * 0.75), fill=C('#5a6a8a'))
            rk = rk.rotate(-40, resample=BICUBIC, center=(c, c))
            img = rk
            d = Comp(img)
            for (x, y, r) in ((0.15, 0.20, 0.035), (0.84, 0.70, 0.03), (0.22, 0.48, 0.02)):
                d.polygon(star_poly(x * S, y * S, r * S * 1.6, r * S * 0.6, 4), fill=C('#ffe14a'))
        elif name == 'clap':
            def hand():
                h = Image.new('RGBA', (S, S), (0, 0, 0, 0))
                q = Comp(h)
                col, sh = C('#ffcc4d'), C('#f0a830')
                for k in range(4):
                    x = S * (0.36 + k * 0.075)
                    top = S * (0.20 + abs(k - 1.4) * 0.03)
                    q.rounded_rectangle((x, top, x + S * 0.068, S * 0.55), radius=S * 0.034, fill=col)
                    q.line([(x + S * 0.068, top + S * 0.08), (x + S * 0.068, S * 0.5)], fill=sh, width=int(S * 0.008))
                q.rounded_rectangle((S * 0.36, S * 0.40, S * 0.663, S * 0.80), radius=S * 0.10, fill=col)
                q.polygon(ellipse_poly(S * 0.33, S * 0.50, S * 0.15, S * 0.05, -0.9), fill=col)
                q.line([(S * 0.40, S * 0.62), (S * 0.55, S * 0.66)], fill=sh, width=int(S * 0.012))
                return h
            hnd = hand()
            left = hnd.rotate(22, resample=BICUBIC, center=(c, S * 0.8), translate=(-S * 0.13, S * 0.02))
            right = hnd.transpose(Image.Transpose.FLIP_LEFT_RIGHT).rotate(-22, resample=BICUBIC, center=(c, S * 0.8), translate=(S * 0.13, S * 0.02))
            img = Image.alpha_composite(img, left)
            img = Image.alpha_composite(img, right)
            d = Comp(img)
            for (a, r0, r1) in ((-0.5, 0.36, 0.46), (0.0, 0.38, 0.48), (0.5, 0.36, 0.46)):
                ang = -math.pi / 2 + a
                d.line([(c + math.cos(ang) * r0 * S, S * 0.48 + math.sin(ang) * r0 * S),
                        (c + math.cos(ang) * r1 * S, S * 0.48 + math.sin(ang) * r1 * S)], fill=C('#ffb020'), width=int(S * 0.035))
        else:
            raise ValueError(name)
    img = outline(img, int(S * 0.022))
    return img.resize((112, 112), LANCZOS)


EMOTES = ['laugh', 'love', 'fire', 'gg', 'wow', 'sad', 'cool', 'hype', 'clap', 'heart']


# =============================================================== video ==

def make_video(src):
    """Animate the 1920x1080 dusk scene and encode HLS 720p/160p plus a 10 s mp4 clip."""
    W0, H0 = src.size
    sx, sy = DUSK['sun'][0] * W0, DUSK['sun'][1] * H0
    bright = src.copy()
    glow(bright, sx, sy, 0.42 * W0, '#ffb070', 0.45, ry=0.38 * H0, gamma=1.6)
    glow(bright, sx, sy, 0.16 * H0, '#ffe8b0', 0.35, gamma=1.8)
    T, FPS = 30, 30
    N = T * FPS
    hls = OUT + '/hls'
    for sub in ('720p', '160p'):
        p = hls + '/' + sub
        if os.path.isdir(p):
            shutil.rmtree(p)
        os.makedirs(p)
    common_v = ['-c:v', 'libx264', '-preset', 'veryfast', '-profile:v', 'main', '-pix_fmt', 'yuv420p',
                '-g', '60', '-keyint_min', '60', '-sc_threshold', '0', '-force_key_frames', 'expr:gte(t,n_forced*2)']
    hls_opts = ['-f', 'hls', '-hls_time', '2', '-hls_playlist_type', 'vod', '-hls_list_size', '0',
                '-hls_flags', 'independent_segments']
    cmd = [FFMPEG, '-y', '-hide_banner', '-loglevel', 'error',
           '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', '1280x720', '-r', str(FPS), '-i', '-',
           '-f', 'lavfi', '-t', str(T), '-i', 'anullsrc=channel_layout=stereo:sample_rate=48000',
           '-filter_complex', '[0:v]split=2[a][b];[b]scale=284:160:flags=lanczos[s]',
           '-map', '[a]', '-map', '1:a'] + common_v + ['-crf', '20', '-c:a', 'aac', '-b:a', '128k', '-ac', '2'] + hls_opts + \
          ['-hls_segment_filename', hls + '/720p/seg%03d.ts', hls + '/720p/index.m3u8',
           '-map', '[s]', '-map', '1:a'] + common_v + ['-crf', '24', '-c:a', 'aac', '-b:a', '64k', '-ac', '2'] + hls_opts + \
          ['-hls_segment_filename', hls + '/160p/seg%03d.ts', hls + '/160p/index.m3u8']
    proc = subprocess.Popen(cmd, stdin=subprocess.PIPE)
    def proj(X, z, e=0.0):
        return dusk_proj(W0, H0, X, z, e)

    def light(frame, X, z, e, col_core, col_halo, vis, k=1.0):
        if vis <= 0.01 or z <= 0.3:
            return
        x, y = proj(X, z, e)
        r = max(1.5, 26.0 * k / z)
        glow(frame, x, y, r * 3.2, col_halo, 0.55 * vis, gamma=1.6)
        glow(frame, x, y, r, col_core, 1.0 * vis, gamma=1.1)

    for fi in range(N):
        t = fi / FPS
        ph = 2 * math.pi * t / T
        pulse = 0.5 - 0.5 * math.cos(2 * math.pi * t / 6.0)
        frame = Image.blend(src, bright, 0.15 + 0.7 * pulse)
        # oncoming car (left lane), 3 per loop
        u = ((t + 2.0) % 10.0) / 10.0
        z = 45.0 * (1 - u) + 0.7 * u
        vis = smooth((45.0 - z) / 12.0)
        for dx in (-0.11, 0.11):
            light(frame, -0.48 + dx, z, 0.10, '#fffaf0', '#ffd8a0', vis, 1.5)
        if vis > 0.01:
            x, y = proj(-0.48, z * 0.8)
            glow(frame, x, y, 70.0 / z * 1.4, '#ffd8a0', 0.25 * vis, ry=22.0 / z, gamma=1.4)
        # car ahead pulling away (right lane), 2 per loop
        u = (t % 15.0) / 15.0
        z = 0.8 + 32.0 * u
        vis = 1.0 - smooth((z - 18.0) / 14.0)
        for dx in (-0.10, 0.10):
            light(frame, 0.46 + dx, z, 0.12, '#ff6a5a', '#ff2a2a', vis * 0.9, 1.2)
        zoom = 1.08 + 0.07 * (0.5 - 0.5 * math.cos(ph))
        cw, ch = W0 / zoom, H0 / zoom
        cx = W0 / 2 + 55 * math.sin(ph)
        cy = 0.5 * H0 + 22 + 18 * math.sin(2 * ph)
        cx = min(max(cx, cw / 2), W0 - cw / 2)
        cy = min(max(cy, ch / 2), H0 - ch / 2)
        out = frame.resize((1280, 720), BICUBIC, box=(cx - cw / 2, cy - ch / 2, cx + cw / 2, cy + ch / 2))
        proc.stdin.write(out.tobytes())
    proc.stdin.close()
    if proc.wait() != 0:
        raise SystemExit('ffmpeg failed while encoding HLS')
    clip = OUT + '/clip.mp4'
    r = subprocess.run([FFMPEG, '-y', '-hide_banner', '-loglevel', 'error', '-i', hls + '/720p/index.m3u8',
                        '-t', '10', '-frames:v', '300', '-c', 'copy', '-movflags', '+faststart', clip])
    if r.returncode != 0:
        raise SystemExit('ffmpeg failed while writing clip.mp4')


# ================================================================ main ==

SPEECH = [
    'Okay chat, wait for the smoke, then we take the left route.',
    'That was so close. One more round and we are in the top one hundred.',
    'Thanks for the five gifted subs, you are amazing.',
    'Let me check the map. The sunset in this city never gets old.',
]


def make_speech():
    """A voice on the stream so live captions have something to write: Windows' offline speech voice
    (System.Speech) reads SPEECH; it replaces the silent track of both HLS versions (the video is copied)."""
    wav = OUT + '/speech.wav'
    lines = ''.join("$p.AppendText('%s'); $p.AppendBreak([TimeSpan]::FromMilliseconds(1600));" % l.replace("'", "''")
                    for l in SPEECH)
    script = ("Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer;"
              "$f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo 48000, 16, 1;"
              "$s.SetOutputToWaveFile('%s', $f); $p = New-Object System.Speech.Synthesis.PromptBuilder; %s"
              "$s.Speak($p); $s.Dispose()" % (wav.replace('/', '\\'), lines))
    subprocess.run(['powershell', '-NoProfile', '-Command', script], check=True)
    for variant in ('720p', '160p'):
        folder = OUT + '/hls/' + variant
        segs = sorted(f for f in os.listdir(folder) if f.endswith('.ts'))
        joined = folder + '/joined.ts'
        with open(joined, 'wb') as out:
            for name in segs:
                with open(folder + '/' + name, 'rb') as f:
                    out.write(f.read())
        voiced = folder + '/voiced.ts'
        subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', '-i', joined, '-i', wav,
                        '-map', '0:v', '-map', '1:a', '-c:v', 'copy', '-af', 'apad', '-t', '%.3f' % (len(segs) * 2.0),
                        '-c:a', 'aac', '-b:a', '96k', '-ar', '48000', '-ac', '2', voiced], check=True)
        for name in segs:
            os.remove(folder + '/' + name)
        subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', '-i', voiced, '-c', 'copy',
                        '-f', 'hls', '-hls_time', '2', '-hls_playlist_type', 'vod',
                        '-hls_segment_filename', folder + '/seg%03d.ts', folder + '/index.m3u8'], check=True)
        os.remove(joined)
        os.remove(voiced)
    os.remove(wav)


def make_vod(loops=6):
    """The 720p loop joined `loops` times into one recording with continuous timestamps (a clip draft's video:
    the clip editor seeks in it, which a looped playlist's restarting timestamps break). Copied, not re-encoded."""
    src = OUT + '/hls/720p'
    dst = OUT + '/hls/vod720'
    os.makedirs(dst, exist_ok=True)
    segs = sorted(f for f in os.listdir(src) if f.endswith('.ts'))
    listing = dst + '/list.txt'
    with open(listing, 'w') as f:
        f.write(''.join("file '../720p/%s'\n" % s for _ in range(loops) for s in segs))
    subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', '-f', 'concat', '-safe', '0',
                    '-i', listing, '-c', 'copy', '-f', 'hls', '-hls_time', '2', '-hls_playlist_type', 'vod',
                    '-hls_segment_filename', dst + '/s%03d.ts', dst + '/index.m3u8'], check=True)
    os.remove(listing)


def main():
    t_all = time.time()
    only = set(sys.argv[1:])

    def want(k):
        return not only or k in only

    for sub in ('scenes', 'thumbs', 'avatars', 'categories', 'banners', 'emotes', 'hls'):
        os.makedirs(OUT + '/' + sub, exist_ok=True)

    dusk1080 = None
    if want('scenes'):
        t = time.time()
        for name in SCENES:
            if name == 'dusk':
                big = render_scene(name, 1920, 1080)
                dusk1080 = big.resize((1920, 1080), LANCZOS)
                dusk1080.save(OUT + '/scenes/dusk_1080.jpg', quality=90)
                full = dusk1080
            else:
                full = render_scene(name, 1280, 720)
            full.resize((1280, 720), LANCZOS).save(OUT + '/scenes/%s.jpg' % name, quality=88)
            full.resize((640, 360), LANCZOS).save(OUT + '/thumbs/%s.jpg' % name, quality=85)
            print('  scene %-7s %.1fs' % (name, time.time() - t))
            t = time.time()
    if want('banners'):
        t = time.time()
        for slug, scene, centre in (('kaanplays', 'dusk', 0.50), ('nightowl', 'neon', 0.37),
                                    ('pixelrun', 'arena', 0.40), ('miradraws', 'gold', 0.52)):
            img = render_scene(scene, 1500, 844).resize((1500, 844), LANCZOS)
            y0 = int(round(centre * 844 - 200))
            y0 = max(0, min(844 - 400, y0))
            img.crop((0, y0, 1500, y0 + 400)).save(OUT + '/banners/%s.jpg' % slug, quality=85)
        print('  banners %.1fs' % (time.time() - t))
    if want('categories'):
        t = time.time()
        for slug, name, fn in CATEGORIES:
            make_category(slug, name, fn).save(OUT + '/categories/%s.jpg' % slug, quality=88)
        print('  categories %.1fs' % (time.time() - t))
    if want('avatars'):
        t = time.time()
        for slug in AV_ORDER:
            make_avatar(slug).save(OUT + '/avatars/%s.png' % slug)
        print('  avatars %.1fs' % (time.time() - t))
    if want('emotes'):
        t = time.time()
        for name in EMOTES:
            make_emote(name).save(OUT + '/emotes/%s.png' % name)
        print('  emotes %.1fs' % (time.time() - t))
    if want('video'):
        t = time.time()
        if dusk1080 is None:
            path = OUT + '/scenes/dusk_1080.jpg'
            dusk1080 = Image.open(path).convert('RGB') if os.path.exists(path) else \
                render_scene('dusk', 1920, 1080).resize((1920, 1080), LANCZOS)
        make_video(dusk1080)
        print('  video %.1fs' % (time.time() - t))
    if sys.platform == 'win32' and (want('video') or want('speech')):
        t = time.time()
        make_speech()
        print('  speech %.1fs' % (time.time() - t))
    if want('video') or want('vod'):
        t = time.time()
        make_vod()
        print('  vod %.1fs' % (time.time() - t))
    print('done in %.1fs' % (time.time() - t_all))


if __name__ == '__main__':
    main()
