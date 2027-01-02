#!/usr/bin/env python3
"""Writes the pictures of the project templates (`crates/prism_studio_core/templates/<id>/picture.png`).

Pure standard library (zlib + struct): no Pillow. The pictures are drawn, not rendered: each says
what the template is about. Run it again after changing a palette; the PNGs are committed.
"""
import math, os, struct, zlib

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "prism_studio_core", "templates")
W, H = 320, 180


def png(path, pix):
    raw = b"".join(b"\x00" + bytes(c for px in pix[y * W:(y + 1) * W] for c in px) for y in range(H))

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    out = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 2, 0, 0, 0))
    out += chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "wb").write(out)


def mix(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


class Canvas:
    def __init__(self, top, bottom):
        self.p = [mix(top, bottom, y / (H - 1)) for y in range(H) for _ in range(W)]

    def set(self, x, y, c, a=1.0):
        if 0 <= x < W and 0 <= y < H:
            i = y * W + x
            self.p[i] = mix(self.p[i], c, a)

    def rect(self, x0, y0, x1, y1, c, a=1.0):
        for y in range(int(y0), int(y1)):
            for x in range(int(x0), int(x1)):
                self.set(x, y, c, a)

    def disc(self, cx, cy, r, c, a=1.0):
        for y in range(int(cy - r) - 1, int(cy + r) + 2):
            for x in range(int(cx - r) - 1, int(cx + r) + 2):
                d = math.hypot(x - cx, y - cy)
                if d <= r:
                    self.set(x, y, c, a)

    def poly(self, pts, c, a=1.0):
        ys = [p[1] for p in pts]
        for y in range(int(min(ys)), int(max(ys)) + 1):
            xs = []
            for i in range(len(pts)):
                (x0, y0), (x1, y1) = pts[i], pts[(i + 1) % len(pts)]
                if (y0 <= y < y1) or (y1 <= y < y0):
                    xs.append(x0 + (y - y0) * (x1 - x0) / (y1 - y0))
            xs.sort()
            for a_, b_ in zip(xs[::2], xs[1::2]):
                for x in range(int(a_), int(b_) + 1):
                    self.set(x, y, c, a)

    def save(self, name):
        png(os.path.join(ROOT, name, "picture.png"), self.p)


def iso(cx, cy, w, h, c, lift=0, top=None):
    """A box seen from the isometric angle: its top and two sides."""
    top = top or c
    l, r = mix(c, (0, 0, 0), 0.25), mix(c, (0, 0, 0), 0.45)
    x, y = cx, cy
    return [
        ([(x, y - h), (x + w, y - h + w / 2), (x, y - h + w), (x - w, y - h + w / 2)], top),
        ([(x - w, y - h + w / 2), (x, y - h + w), (x, y + w), (x - w, y + w / 2)], l),
        ([(x + w, y - h + w / 2), (x, y - h + w), (x, y + w), (x + w, y + w / 2)], r),
    ]


# Empty 3D: a floor, a cube, a sun.
c = Canvas((20, 28, 48), (60, 76, 110))
c.disc(262, 38, 16, (255, 226, 160))
for poly, col in iso(160, 112, 78, 0, (84, 98, 120)):
    c.poly(poly, col)
for poly, col in iso(160, 96, 30, 36, (242, 140, 52), top=(255, 178, 96)):
    c.poly(poly, col)
c.save("empty-3d")

# Top-down shooter: an arena seen from above, the player in the middle, drones round it, shots.
c = Canvas((14, 18, 34), (24, 30, 58))
for i in range(0, W, 20):
    c.rect(i, 0, i + 1, H, (60, 78, 130), 0.25)
for j in range(0, H, 20):
    c.rect(0, j, W, j + 1, (60, 78, 130), 0.25)
for k in range(9):
    a = k * math.tau / 9 + 0.3
    x, y = 160 + 100 * math.cos(a), 90 + 62 * math.sin(a)
    c.poly([(x, y - 9), (x + 8, y + 7), (x - 8, y + 7)], (255, 96, 140))
for t in range(1, 5):
    c.disc(160 + 14 * t, 90 - 12 * t, 3, (255, 232, 140))
    c.disc(160 - 20 * t, 90 + 5 * t, 3, (255, 232, 140), 0.8)
c.disc(160, 90, 11, (110, 220, 255))
c.disc(160, 90, 5, (255, 255, 255))
c.save("top-down-shooter")

# Isometric puzzle: a room of tiles, crates, a pad that glows.
c = Canvas((28, 24, 44), (52, 44, 72))
for gx in range(5):
    for gy in range(5):
        x, y = 160 + (gx - gy) * 26, 56 + (gx + gy) * 13
        tone = (70, 78, 102) if (gx + gy) % 2 else (82, 92, 118)
        for poly, col in iso(x, y, 26, 0, tone):
            c.poly(poly, col)
x, y = 160 + (3 - 3) * 26, 56 + 6 * 13
for poly, col in iso(x, y, 20, 0, (255, 205, 90), top=(255, 230, 150)):
    c.poly(poly, col)
for gx, gy in ((1, 2), (3, 1)):
    x, y = 160 + (gx - gy) * 26, 56 + (gx + gy) * 13
    for poly, col in iso(x, y - 2, 16, 18, (196, 128, 70), top=(228, 164, 100)):
        c.poly(poly, col)
c.save("isometric-puzzle")

# UI menu: a veil with three buttons.
c = Canvas((18, 22, 40), (34, 52, 92))
c.disc(240, 40, 60, (80, 120, 220), 0.12)
c.disc(70, 150, 70, (120, 90, 220), 0.12)
c.rect(112, 22, 208, 36, (223, 243, 255))
for i in range(3):
    y = 62 + i * 36
    c.rect(100, y, 220, y + 26, (36, 80, 138) if i != 0 else (59, 123, 196))
    c.rect(124, y + 11, 196, y + 15, (223, 243, 255), 0.85)
c.save("ui-menu")

# 2D pixel: a night sky, a ground strip and a little figure on it.
c = Canvas((18, 22, 40), (40, 50, 90))
c.rect(0, 128, W, H, (56, 76, 66))
c.rect(0, 128, W, 132, (80, 110, 88))
for sx, sy in ((30, 20), (80, 44), (150, 18), (230, 36), (284, 60), (260, 14)):
    c.rect(sx, sy, sx + 2, sy + 2, (255, 240, 200))
c.rect(140, 80, 180, 100, (240, 200, 160))
c.rect(140, 80, 180, 86, (90, 50, 30))
c.rect(150, 90, 154, 94, (20, 20, 30))
c.rect(166, 90, 170, 94, (20, 20, 30))
c.rect(136, 100, 184, 128, (200, 60, 60))
c.rect(146, 128, 154, 144, (50, 60, 110))
c.rect(166, 128, 174, 144, (50, 60, 110))
c.save("2d-pixel")

# Phone game: an upright phone with bubbles that rise in it.
c = Canvas((10, 34, 52), (16, 70, 92))
c.rect(118, 8, 202, 172, (14, 18, 26))
c.rect(122, 14, 198, 166, (12, 62, 84))
c.disc(160, 19, 2.5, (14, 18, 26))
for bx, by, br, col in ((146, 128, 13, (90, 217, 242)), (176, 92, 13, (90, 217, 242)), (143, 66, 13, (90, 217, 242)), (172, 48, 7, (255, 184, 107))):
    c.disc(bx, by, br, col)
    c.disc(bx - br * 0.35, by - br * 0.35, br * 0.28, (240, 253, 255), 0.8)
for bx, by, br in ((52, 130, 20), (78, 60, 11), (262, 100, 24), (238, 38, 9), (288, 158, 12)):
    c.disc(bx, by, br, (90, 217, 242), 0.16)
c.save("phone-game")
