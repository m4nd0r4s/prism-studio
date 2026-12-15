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


def dungeon():
    d = os.path.join(ROOT, "prism.dungeon-gen")
    w, h = 320, 200
    pix, rect, disc = canvas(w, h, (16, 18, 28))
    floor, wall, orange = (86, 100, 124), (56, 62, 82), (255, 168, 64)
    rooms = [(24, 28, 96, 70), (150, 20, 150, 56), (60, 120, 100, 56), (200, 112, 96, 66)]
    # corridors first, then the rooms over them, walls round everything
    for (x0, y0, x1, y1) in [(96, 60, 150, 72), (200, 70, 212, 122), (100, 140, 200, 152), (70, 98, 82, 124)]:
        rect(x0 - 3, y0 - 3, x1 + 3, y1 + 3, wall)
    for (x, y, rw, rh) in rooms:
        rect(x - 4, y - 4, x + rw + 4, y + rh + 4, wall)
    for (x0, y0, x1, y1) in [(96, 60, 150, 72), (200, 70, 212, 122), (100, 140, 200, 152), (70, 98, 82, 124)]:
        rect(x0, y0, x1, y1, floor)
    for (x, y, rw, rh) in rooms:
        rect(x, y, x + rw, y + rh, floor)
    disc(48, 62, 8, orange)
    rect(262, 134, 276, 148, (96, 200, 240))
    png(os.path.join(d, "preview.png"), w, h, pix)


def tilemap():
    d = os.path.join(ROOT, "prism.tilemap")
    w, h = 320, 200
    pix, rect, disc = canvas(w, h, (18, 22, 36))
    cell = 24
    colours = {".": None, "f": (86, 100, 124), "w": (56, 62, 82), "t": (255, 168, 64), "o": (46, 120, 170)}
    rows = [
        "wwwwwwwwwwww",
        "wffffffwffow",
        "wffffffwffow",
        "wfftffffffow",
        "wffffffwffow",
        "wwwwfwwwwwww",
    ]
    ox, oy = (w - 12 * cell) // 2, 28
    for r, line in enumerate(rows):
        for c, ch in enumerate(line):
            col = colours[ch]
            if col:
                rect(ox + c * cell, oy + r * cell, ox + (c + 1) * cell - 2, oy + (r + 1) * cell - 2, col)
    # the grid lines of the plane under the cells
    for r in range(len(rows) + 1):
        rect(ox, oy + r * cell - 1, ox + 12 * cell, oy + r * cell, (40, 48, 70))
    for c in range(13):
        rect(ox + c * cell - 1, oy, ox + c * cell, oy + len(rows) * cell, (40, 48, 70))
    # the brush
    rect(ox + 4 * cell, oy + 3 * cell, ox + 5 * cell - 2, oy + 4 * cell - 2, (96, 200, 240))
    png(os.path.join(d, "preview.png"), w, h, pix)


def sphere(pix, w, h, cx, cy, r, base, shine=0.5, light=(-0.5, -0.6, 0.62)):
    for y in range(int(cy - r) - 1, int(cy + r) + 2):
        for x in range(int(cx - r) - 1, int(cx + r) + 2):
            dx, dy = (x - cx) / r, (y - cy) / r
            q = dx * dx + dy * dy
            if 0 <= x < w and 0 <= y < h and q <= 1:
                nz = math.sqrt(1 - q)
                lam = max(0.0, dx * light[0] + dy * light[1] + nz * light[2])
                spec = max(0.0, lam) ** (8 + 60 * shine) * shine
                c = tuple(max(0, min(255, int(base[i] * (0.28 + 0.8 * lam) + 255 * spec))) for i in range(3))
                pix[y * w + x] = c


MATERIALS = [
    ("gold", (230, 180, 60), 0.9), ("copper", (200, 110, 70), 0.85), ("steel", (150, 156, 166), 0.8),
    ("chrome", (210, 216, 226), 1.0), ("plastic", (210, 50, 50), 0.6), ("rubber", (40, 40, 44), 0.05),
    ("ceramic", (235, 232, 224), 0.7), ("neon", (60, 230, 240), 0.4), ("slate", (84, 92, 104), 0.1),
    ("sandstone", (205, 176, 120), 0.1), ("concrete", (150, 150, 146), 0.1), ("wood", (150, 100, 56), 0.15),
]


def material_pack():
    d = os.path.join(ROOT, "prism.material-pack")
    w, h = 320, 200
    pix, rect, disc = canvas(w, h, (18, 22, 36))
    for i, (_, col, shine) in enumerate(MATERIALS):
        r, c = divmod(i, 4)
        sphere(pix, w, h, 46 + c * 76, 42 + r * 56, 24, col, shine)
    png(os.path.join(d, "preview.png"), w, h, pix)
    # the gallery: bigger, with the names' colours
    gw, gh = 640, 420
    gp, grect, gdisc = canvas(gw, gh, (18, 22, 36))
    for i, (_, col, shine) in enumerate(MATERIALS):
        r, c = divmod(i, 4)
        sphere(gp, gw, gh, 80 + c * 160, 72 + r * 120, 50, col, shine)
    png(os.path.join(d, "gallery", "materials.png"), gw, gh, gp)


if __name__ == "__main__":
    if len(sys.argv) > 1:
        for name in sys.argv[1:]:
            globals()[name]()
        sys.exit(0)
    prototype()
    ui_kit()
    watercolour()
    array_tool()
    print("wrote the previews", file=sys.stderr)
