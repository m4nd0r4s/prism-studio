#!/usr/bin/env python3
"""Writes the sample sprite strips of the `2d-pixel` template (`templates/2d-pixel/files/assets/sprites/`).

Pure standard library (zlib + struct). Each strip is 4 frames of 16 x 16 RGBA; the PNGs are committed.
"""
import os, struct, zlib

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "prism_studio_core",
                   "templates", "2d-pixel", "files", "assets", "sprites")
C = 16
SKIN, HAIR, COAT, LEGS, EYE = (240, 200, 160), (90, 50, 30), (200, 60, 60), (50, 60, 110), (20, 20, 30)


def frame(bob, step):
    """One 16 x 16 frame: a small figure; `bob` lifts the body a pixel, `step` spreads the legs."""
    px = [[(0, 0, 0, 0)] * C for _ in range(C)]

    def put(x, y, c):
        if 0 <= x < C and 0 <= y < C:
            px[y][x] = c + (255,)

    top = 2 + bob
    for x in range(5, 11):
        for y in range(top, top + 5):
            put(x, y, SKIN)
    for x in range(5, 11):
        put(x, top, HAIR)
        put(x, top + 1, HAIR) if x in (5, 10) else None
    put(6, top + 2, EYE)
    put(9, top + 2, EYE)
    for x in range(4, 12):
        for y in range(top + 5, top + 10):
            put(x, y, COAT)
    legs = [(5, 6), (9, 10)] if step == 0 else ([(4, 5), (10, 11)] if step == 1 else [(6, 7), (8, 9)])
    for a, b in legs:
        for x in (a, b):
            for y in range(top + 10, 15):
                put(x, y, LEGS)
    return px


def strip(name, frames):
    w, h = C * len(frames), C
    rows = []
    for y in range(h):
        row = b"\x00"
        for f in frames:
            for x in range(C):
                row += bytes(f[y][x])
        rows.append(row)

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
    data += chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b"")
    os.makedirs(OUT, exist_ok=True)
    open(os.path.join(OUT, name), "wb").write(data)


strip("hero_idle.png", [frame(0, 0), frame(0, 0), frame(1, 0), frame(1, 0)])
strip("hero_walk.png", [frame(0, 1), frame(1, 0), frame(0, 2), frame(1, 0)])
