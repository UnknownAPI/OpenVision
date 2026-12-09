"""Generates the synthetic images of the vision-studio demonstration.

The parts are those of the fixtured-inspection example: a 41 x 13 px bar
with a 13 x 13 px block on one side, bright (210) on a dark background (40),
160 x 120 px, 8-bit gray PGM. Added here: `round.pgm`, a disc that has a
centre but no orientation, so no part frame can be found. The dataset also
lists `gone.pgm`, which is deliberately not generated. Run from this
directory:

    python3 make_images.py
"""

import math

W, H = 160, 120


def part(x, y, degrees, block_height=12.0):
    a = math.radians(degrees)
    s, c = math.sin(a), math.cos(a)
    data = bytearray([40] * (W * H))
    for j in range(H):
        for i in range(W):
            dx, dy = i + 0.5 - x, j + 0.5 - y
            u, v = dx * c + dy * s, -dx * s + dy * c
            bar = abs(u) <= 20 and abs(v) <= 6
            block = 8 <= u <= 20 and 6 <= v <= 6 + block_height
            if bar or block:
                data[j * W + i] = 210
    return data


def disc(x, y, radius):
    data = bytearray([40] * (W * H))
    for j in range(H):
        for i in range(W):
            if math.hypot(i + 0.5 - x, j + 0.5 - y) < radius:
                data[j * W + i] = 210
    return data


def with_debris(data, x, y, size=3):
    for j in range(y, y + size):
        for i in range(x, x + size):
            data[j * W + i] = 210
    return data


def blank():
    return bytearray([40] * (W * H))


def write(name, data):
    with open(name, "wb") as f:
        f.write(b"P5\n%d %d\n255\n" % (W, H))
        f.write(bytes(data))


write("nominal.pgm", part(60, 50, 0))
write("translated.pgm", part(100, 72, 0))
write("rotated.pgm", part(80, 60, 35))
write("short_block.pgm", part(60, 50, 0, block_height=5))
write("debris.pgm", with_debris(part(60, 50, 0), 62, 20))
write("missing.pgm", blank())
write("round.pgm", disc(60, 50, 12))
write("at_edge.pgm", part(24, 60, 0))
