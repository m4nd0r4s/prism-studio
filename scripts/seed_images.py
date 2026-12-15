#!/usr/bin/env python3
"""Writes the preview pictures of the seed packages (`packages/*/preview.png`, `gallery/*.png`).

Pure standard library (zlib + struct): no Pillow. The pictures are drawn, not rendered: they say
what the package is about (a grid, a dark kit, a wash), so the Marketplace card has a face.
Run it again after changing a palette; the PNGs are committed.
"""
import math, os, struct, sys, zlib

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "packages")


def png(path, w, h, pix):
    raw = b"".join(b"\x00" + bytes(c for px in pix[y * w:(y + 1) * w] for c in px) for y in range(h))

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    out = b"\x89PNG\r\n\x1a\n"
    out += chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    out += chunk(b"IDAT", zlib.compress(raw, 9))
    out += chunk(b"IEND", b"")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(out)


def mix(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


def grid(w, h, a, b, line, cell=32, width=2):
    pix = []
    for y in range(h):
        for x in range(w):
            c = a if ((x // cell) + (y // cell)) % 2 == 0 else b
            if x % cell < width or y % cell < width:
                c = line
            pix.append(c)
    return pix


def hash2(x, y):
    n = (x * 374761393 + y * 668265263) & 0xFFFFFFFF
    n = (n ^ (n >> 13)) * 1274126177 & 0xFFFFFFFF
    return ((n ^ (n >> 16)) & 0xFFFF) / 65535.0


def vnoise(x, y):
    xi, yi = math.floor(x), math.floor(y)
    xf, yf = x - xi, y - yi
    u, v = xf * xf * (3 - 2 * xf), yf * yf * (3 - 2 * yf)
    a = hash2(xi, yi) * (1 - u) + hash2(xi + 1, yi) * u
    b = hash2(xi, yi + 1) * (1 - u) + hash2(xi + 1, yi + 1) * u
    return a * (1 - v) + b * v


def prototype():
    d = os.path.join(ROOT, "prism.prototype-materials")
    w, h = 320, 200
    png(os.path.join(d, "preview.png"), w, h, grid(w, h, (88, 92, 100), (70, 74, 82), (200, 204, 212), 40, 2))
    # the gallery: the six variants side by side
    cols = [
        ((70, 74, 82), (52, 55, 62)), ((200, 204, 212), (176, 180, 188)), ((236, 142, 62), (210, 120, 46)),
        ((96, 172, 98), (78, 150, 80)), ((82, 132, 214), (64, 112, 192)), ((214, 84, 84), (192, 66, 66)),
    ]
    sw = 96
    pix = []
    for y in range(sw):
        for ci, (a, b) in enumerate(cols):
            for x in range(sw):
                c = a if ((x // 24) + (y // 24)) % 2 == 0 else b
                if x % 24 < 2 or y % 24 < 2:
                    c = mix(a, (255, 255, 255), 0.35)
                pix.append(c)
    png(os.path.join(d, "gallery/variants.png"), sw * len(cols), sw, pix)


def ui_kit():
    d = os.path.join(ROOT, "prism.ui-kit-dark")
    w, h = 320, 200
    bg, panel, accent, accent2 = (14, 18, 34), (22, 34, 79), (179, 242, 255), (255, 153, 217)
    pix = [bg] * (w * h)

    def rect(x0, y0, x1, y1, c):
        for y in range(y0, y1):
            for x in range(x0, x1):
                pix[y * w + x] = c

    rect(40, 30, 280, 170, panel)
    rect(60, 48, 200, 58, accent)
    rect(60, 70, 160, 76, mix(panel, (255, 255, 255), 0.4))
    rect(60, 84, 180, 90, mix(panel, (255, 255, 255), 0.25))
    rect(60, 118, 150, 150, (59, 87, 196))
    rect(164, 118, 254, 150, (36, 56, 130))
    rect(70, 130, 140, 138, (255, 255, 255))
    rect(176, 130, 244, 138, accent2)
    png(os.path.join(d, "preview.png"), w, h, pix)


def watercolour():
    d = os.path.join(ROOT, "prism.watercolour")
    w, h = 320, 200
    inks = [(0.72, 0.55, 0.36), (0.28, 0.36, 0.62)]
    pix = []
    for y in range(h):
        for x in range(w):
            base = inks[0] if x < w // 2 else inks[1]
            wash = 0.55 * vnoise(x / 60, y / 60) + 0.3 * vnoise(x / 28 + 5, y / 28) + 0.15 * vnoise(x / 11 + 9, y / 11)
            dens = 1.22 - 0.44 * wash
            grain = (vnoise(x / 2.2, y / 2.2) - 0.5) * 0.18
            e = min(x % (w // 2), y, (w // 2) - 1 - x % (w // 2), h - 1 - y)
            pool = 1 - 0.45 * (1 - min(1, e / 14.0)) if e < 14 else 1
            pix.append(tuple(max(0, min(255, int(255 * c * dens * (1 + grain) * pool))) for c in base))
    png(os.path.join(d, "preview.png"), w, h, pix)


def canvas(w, h, bg):
    pix = [bg] * (w * h)

    def rect(x0, y0, x1, y1, c):
        for y in range(max(0, y0), min(h, y1)):
            for x in range(max(0, x0), min(w, x1)):
                pix[y * w + x] = c

    def disc(cx, cy, r, c):
        for y in range(int(cy - r) - 1, int(cy + r) + 2):
            for x in range(int(cx - r) - 1, int(cx + r) + 2):
                if 0 <= x < w and 0 <= y < h and (x - cx) ** 2 + (y - cy) ** 2 <= r * r:
                    pix[y * w + x] = c

    return pix, rect, disc


def array_tool():
    d = os.path.join(ROOT, "prism.array-tool")
    w, h = 320, 200
    pix, rect, disc = canvas(w, h, (18, 22, 36))
    cyan, orange = (96, 200, 240), (255, 168, 64)
    # a grid of copies on the left, the first one orange
    for r in range(3):
        for c in range(4):
            x, y = 28 + c * 30, 52 + r * 30
            rect(x, y, x + 20, y + 20, orange if (r, c) == (0, 0) else cyan)
    # a circle of copies on the right
    for k in range(10):
        a = 2 * math.pi * k / 10
        disc(238 + 46 * math.cos(a), 100 + 46 * math.sin(a), 9, orange if k == 0 else cyan)
    png(os.path.join(d, "preview.png"), w, h, pix)


if __name__ == "__main__":
    prototype()
    ui_kit()
    watercolour()
    array_tool()
    print("wrote the previews", file=sys.stderr)
