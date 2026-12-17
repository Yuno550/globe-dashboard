#!/usr/bin/env python3
"""Draws the app icon (a dark globe with a lit band of light across it) and
writes it as a Windows .ico with sizes from 16 to 256 pixels.

Made in code with the Python standard library only, so the repo holds no
image files from anywhere else. Usage: make_icon.py OUT.ico
The copy in use is crates/server/assets/app.ico (built into the Windows
program and used by the installer); run this again to change it.
"""
import math
import struct
import sys
import zlib

SIZES = [16, 24, 32, 48, 64, 128, 256]


def mix(a, b, t):
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(len(a)))


def sample(x, y, size):
    """Colour (r, g, b, a in 0..1) at a point; x, y run from -1 to 1."""
    r = math.hypot(x, y)
    edge = 0.94
    if r > 1.0:
        return (0, 0, 0, 0)
    # A thin bright rim just outside the globe.
    if r > edge:
        t = (r - edge) / (1.0 - edge)
        a = max(0.0, 1.0 - abs(t - 0.35) * 2.2)
        return (0.35, 0.95, 0.85, a)
    # The globe: deep blue, lighter toward the upper left.
    nz = math.sqrt(max(0.0, 1.0 - (r / edge) ** 2))
    nx, ny = x / edge, y / edge
    light = max(0.0, -0.45 * nx - 0.55 * ny + 0.7 * nz)
    base = mix((0.02, 0.06, 0.11), (0.05, 0.22, 0.34), light)
    col = list(base)
    # Latitude and longitude lines (only where there's room to see them).
    if size >= 32:
        # The globe leans its north pole toward the viewer a little.
        t = 0.4
        ty = ny * math.cos(t) - nz * math.sin(t)
        tz = ny * math.sin(t) + nz * math.cos(t)
        lat = math.asin(max(-1.0, min(1.0, -ty)))
        lon = math.atan2(nx, tz)
        w = 0.03 if size >= 64 else 0.055
        on = 0.0
        for k in (-2, -1, 0, 1, 2):
            if abs(lat - k * math.pi / 6) < w:
                on = 1.0
        if abs(lat) < 1.3:
            for k in range(-6, 6):
                if abs(lon - k * math.pi / 6) < w / max(0.3, math.cos(lat)):
                    on = 1.0
        col = list(mix(col, (0.18, 0.55, 0.62), 0.35 * on))
    # A curved band of green light across the upper half, fading at its ends.
    cy = -0.05 + 0.55 * (x * x) - 0.2
    d = abs(y - cy)
    band = math.exp(-((d / 0.13) ** 2)) * max(0.0, 1.0 - abs(x) * 0.9)
    glow = math.exp(-((d / 0.32) ** 2)) * 0.35 * max(0.0, 1.0 - abs(x))
    col = list(mix(col, (0.30, 1.0, 0.62), min(1.0, band * 0.95)))
    col = list(mix(col, (0.45, 0.35, 0.95), min(1.0, glow * 0.6 * max(0.0, -y))))
    return (col[0], col[1], col[2], 1.0)


def render(size, ss=3):
    rows = []
    for py in range(size):
        row = bytearray([0])  # PNG filter: none
        for px in range(size):
            acc = [0.0, 0.0, 0.0, 0.0]
            for sy in range(ss):
                for sx in range(ss):
                    x = ((px + (sx + 0.5) / ss) / size) * 2 - 1
                    y = ((py + (sy + 0.5) / ss) / size) * 2 - 1
                    r, g, b, a = sample(x, y, size)
                    acc[0] += r * a
                    acc[1] += g * a
                    acc[2] += b * a
                    acc[3] += a
            n = ss * ss
            a = acc[3] / n
            if a > 0:
                rgb = [min(255, round(acc[i] / acc[3] * 255)) for i in range(3)]
            else:
                rgb = [0, 0, 0]
            row += bytes(rgb + [min(255, round(a * 255))])
        rows.append(bytes(row))
    return b"".join(rows)


def png(size):
    raw = render(size)

    def chunk(kind, data):
        c = struct.pack(">I", len(data)) + kind + data
        return c + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def ico(sizes):
    images = [png(s) for s in sizes]
    head = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    dirs = b""
    for s, data in zip(sizes, images):
        dirs += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    return head + dirs + b"".join(images)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: make_icon.py OUT.ico")
    with open(sys.argv[1], "wb") as f:
        f.write(ico(SIZES))
    print("wrote", sys.argv[1])
