#!/usr/bin/env python3
"""Cuts the straight-down view of each aircraft class and vessel kind out of
God's Eye View's view sheets (public/sprites/aircraft-views.webp and
vessel-views.webp, MIT, Copyright (c) 2026 Bilawal Sidhu, rendered by that
project from its own procedural fleet models) into two small strips the globe
draws planes and ships with: web/models/plane-sprites.png and ship-sprites.png.

Usage: python3 -I tools/gev_sprites.py <god's-eye-view checkout> <out dir>
Needs Pillow. Each strip is 64 px cells, grey and alpha, nose up, in the order
of PLANE_CLASSES and SHIP_KINDS in crates/globe/src/gev.rs.
"""
import json
import sys
from pathlib import Path

from PIL import Image

CELL = 64
PLANES = ["airliner", "widebody", "quadjet", "turboprop", "light", "glider", "fastjet", "bizjet", "uav", "helicopter"]
SHIPS = ["cargo", "tanker", "passenger", "highspeed", "fishing", "tug", "sailing", "pleasure", "military", "other"]


def strip(sheet_png, manifest, names, out):
    m = json.loads(Path(manifest).read_text())
    cols = m["columns"]
    per = sum(m["rings"])  # cells one frame of one subject owns
    im = Image.open(sheet_png).convert("RGBA")
    res = Image.new("LA", (CELL * len(names), CELL))
    for i, n in enumerate(names):
        s = m["subjects"][n]
        first = s["first"]
        # A subject with frames (the helicopter's rotor): take the middle, still one.
        if "frames" in s:
            first += per * (s["frames"]["count"] // 2)
        r, c = divmod(first, cols)  # ring 0, frame 0: straight down, nose up
        cell = im.crop((c * CELL, r * CELL, c * CELL + CELL, r * CELL + CELL))
        res.paste(Image.merge("LA", (cell.getchannel("R"), cell.getchannel("A"))), (i * CELL, 0))
    res.save(out, optimize=True)
    print(out, res.size)


def main():
    gev, out = Path(sys.argv[1]), Path(sys.argv[2])
    strip(gev / "public/sprites/aircraft-views.webp", gev / "src/data/aircraftViews.json", PLANES, out / "plane-sprites.png")
    strip(gev / "public/sprites/vessel-views.webp", gev / "src/data/vesselViews.json", SHIPS, out / "ship-sprites.png")


if __name__ == "__main__":
    main()
