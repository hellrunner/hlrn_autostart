"""Draws the app icon from scratch and saves every variant: python draw_icon.py preview.png"""
import sys
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw

S = 1536                      # drawn large, shrunk later
BLACK, RED, DEEP, WHITE = (9, 9, 9), (178, 28, 32), (96, 18, 20), (214, 205, 195)
U = S / 100                   # all coordinates are 0..100

def layer():
    return Image.new("L", (S, S))

def blade(d, a, b, w, fat=0.45, rag=0.10, seed=0, n=26, bend=0.0):
    """A stroke sharp at both ends, with torn edges. fat: where it is widest."""
    rng = np.random.default_rng(seed)
    a, b = np.array(a, float), np.array(b, float)
    v = b - a; L = np.hypot(*v); t = v / L; m = np.array([-t[1], t[0]])
    left, right = [], []
    for s in np.linspace(0, 1, n):
        k = (s / fat) ** 0.55 if s < fat else ((1 - s) / (1 - fat)) ** 0.55
        c = a + v * s + m * bend * L * np.sin(np.pi * s)
        j = rng.normal(0, rag, 2) * w * (0 < s < 1)
        left.append(tuple((c + m * (w / 2 * k + j[0])) * U)); right.append(tuple((c - m * (w / 2 * k + j[1])) * U))
    d.polygon(left + right[::-1], fill=255)

def thorns(d, a, b, size, seed, count):
    """Little spikes growing off a stroke."""
    rng = np.random.default_rng(seed)
    a, b = np.array(a, float), np.array(b, float)
    t = (b - a) / np.hypot(*(b - a)); m = np.array([-t[1], t[0]])
    for i in range(count):
        p = a + (b - a) * rng.uniform(0.18, 0.82)
        side = 1 if i % 2 else -1
        q = p + m * side * size * rng.uniform(0.7, 1.3) + t * size * rng.uniform(-0.9, 0.9)
        blade(d, p - m * side * 2, q, 2.6, 0.25, 0.05, seed + i)

def ring(d, r, w, start, end, seed, cx=50, cy=50):
    """Brush ring: thickness breathes, ends are sharp. Angles in degrees, 0 = top, clockwise."""
    rng = np.random.default_rng(seed)
    n = 220; out, inn = [], []
    wob = np.convolve(rng.normal(0, 1, n + 20), np.ones(7) / 7, "same")[10:n + 10]
    for i, s in enumerate(np.linspace(0, 1, n)):
        an = np.radians(start + (end - start) * s)
        k = min(1, (s / 0.10) ** 0.7, ((1 - s) / 0.22) ** 0.7) if 0 < s < 1 else 0
        k *= 0.82 + 0.25 * np.sin(s * 5 + 1)
        c = np.array([np.sin(an), -np.cos(an)])
        o = r + w / 2 * k + wob[i] * 0.55 * k; q = r - w / 2 * k + wob[-i] * 0.55 * k
        out.append(((cx + c[0] * o) * U, (cy + c[1] * o) * U)); inn.append(((cx + c[0] * q) * U, (cy + c[1] * q) * U))
    d.polygon(out + inn[::-1], fill=255)

def glitch(mask, seed, count, shift):
    a, rng = np.asarray(mask).copy(), np.random.default_rng(seed)
    for _ in range(count):
        y, h = int(rng.uniform(0.2, 0.8) * S), int(rng.uniform(0.006, 0.022) * S)
        a[y:y + h] = np.roll(a[y:y + h], int(rng.choice([-1, 1]) * rng.uniform(0.4, 1) * shift * U), axis=1)
    return Image.fromarray(a)

def tile():
    im = Image.new("RGBA", (S, S)); d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, S - 1, S - 1), int(S * 0.17), fill=BLACK + (255,))
    return im

def H(d, k=1.0, detail=True, fat=11):
    """Thorny H with uneven legs and a crossbar that cuts through both."""
    p = lambda x, y: (50 + (x - 50) * k, 50 + (y - 50) * k)
    legs = [(p(37, 12), p(32, 90), fat, 1), (p(66, 8), p(65, 86), fat, 2)]
    for a, b, w, s in legs:
        blade(d, a, b, w * k, 0.42, 0.07 if detail else 0.02, s)
        if detail: thorns(d, a, b, 9 * k, s * 10, 5)
    blade(d, p(14, 58), p(88, 42), fat * 0.72 * k, 0.5, 0.07 if detail else 0.02, 3)

def variant(name, small=False):
    im = tile()
    red, white = layer(), layer(); r, w = ImageDraw.Draw(red), ImageDraw.Draw(white)
    if name == "A":            # H inside an open power ring
        ring(r, 38, 13 if small else 9, 28, 338, 4)
        H(w, 0.70 if not small else 0.74, not small, 11 if not small else 16)
    elif name == "B":          # power sign: the bar is a blade
        ring(r, 32, 14 if small else 11, 32, 330, 9, cy=54)
        blade(w, (50, 5), (50, 74), 15 if small else 12, 0.32, 0.03, 5)
        blade(w, (33, 27), (67, 25), 7 if small else 5, 0.5, 0.03, 6)
        if not small: thorns(w, (50, 12), (50, 62), 7, 40, 4)
    elif name == "C":          # H split by a red cut
        H(w, 0.98, not small, 14 if not small else 18)
        cut = layer(); blade(ImageDraw.Draw(cut), (2, 74), (98, 27), 17 if small else 14, 0.5, 0.03, 8)
        white = Image.fromarray(np.where(np.asarray(cut) > 0, 0, np.asarray(white)).astype("uint8"))
        blade(r, (4, 73), (97, 28), 9 if small else 6.5, 0.45, 0.06, 8)
    elif name == "D":          # both: the cut H inside the open ring
        ring(r, 41, 11 if small else 7, 28, 338, 4)
        H(w, 0.76, not small, 12 if not small else 18)
        cut = layer(); blade(ImageDraw.Draw(cut), (8, 70), (92, 30), 15 if small else 11, 0.5, 0.03, 8)
        white = Image.fromarray(np.where(np.asarray(cut) > 0, 0, np.asarray(white)).astype("uint8"))
        blade(r, (12, 68), (88, 32), 7.5 if small else 5, 0.45, 0.06, 8)
    if not small:
        white, red = glitch(white, 3, 7, 3.5), glitch(red, 5, 6, 3)
    im.paste(RED, (0, 0), red); im.paste(WHITE, (0, 0), white)
    # keep everything inside the rounded tile
    a = Image.new("L", (S, S)); ImageDraw.Draw(a).rounded_rectangle((0, 0, S - 1, S - 1), int(S * 0.17), fill=255); im.putalpha(a)
    return im

def save(name, folder):
    """icon_<name>.ico with every size, and the 64 px window icon as raw RGBA."""
    big, small = variant(name), variant(name, True)
    sizes = {n: (small if n <= 40 else big).resize((n, n), Image.LANCZOS) for n in (256, 128, 64, 48, 40, 32, 24, 20, 16)}
    sizes[256].save(folder / f"icon_{name}.ico", append_images=[v for k, v in sizes.items() if k != 256], sizes=[(k, k) for k in sizes])
    (folder / f"icon_{name}.rgba").write_bytes(sizes[64].tobytes())

if __name__ == "__main__":
    for n in "ACD":
        save(n, Path(__file__).parent)
    p = Image.new("RGB", (1110, 480), (46, 46, 52))
    for i, n in enumerate("ACD"):
        x = 20 + i * 365; big, sm = variant(n), variant(n, True)
        t = big.resize((340, 340), Image.LANCZOS); p.paste(t, (x, 20), t)
        for z in (64, 48, 32, 24, 16):
            t = (big if z >= 48 else sm).resize((z, z), Image.LANCZOS); p.paste(t, (x, 385), t); x += z + 12
    p.save(sys.argv[1])
