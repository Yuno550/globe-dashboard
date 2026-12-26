#!/usr/bin/env python3
"""Makes web/data/plates.txt, the plate boundaries that ship with the app, from the GeoJSON files
PB2002_steps.json and PB2002_plates.json of https://github.com/fraxen/tectonicplates (ODC-By 1.0).

Usage: python3 -I plates.py <PB2002_steps.json> <PB2002_plates.json> > plates.txt

Bird's model holds about 5,800 short steps. Steps of one boundary and kind that follow each other are
joined into one line, points that move a line by less than 0.02 degrees are dropped, and positions are
kept to 2 decimals (about 1 km). Rows: kind|plate|plate|lat,lon lat,lon ...
"""
import json
import math
import re
import sys

KINDS = {"SUB": "s", "OCB": "c", "CCB": "c", "OSR": "r", "CRB": "r", "OTF": "t", "CTF": "t"}
TOLERANCE = 0.02


def thin(p):
    """Douglas-Peucker in degrees."""
    if len(p) < 3:
        return p
    (x0, y0), (x1, y1) = p[0], p[-1]
    dx, dy = x1 - x0, y1 - y0
    n = math.hypot(dx, dy)

    def off(q):
        if n == 0:
            return math.hypot(q[0] - x0, q[1] - y0)
        return abs((q[0] - x0) * dy - (q[1] - y0) * dx) / n

    i = max(range(1, len(p) - 1), key=lambda k: off(p[k]))
    if off(p[i]) <= TOLERANCE:
        return [p[0], p[-1]]
    return thin(p[: i + 1])[:-1] + thin(p[i:])


def main():
    steps = json.load(open(sys.argv[1], encoding="utf-8"))["features"]
    plates = json.load(open(sys.argv[2], encoding="utf-8"))["features"]
    names = {p["properties"]["Code"]: p["properties"]["PlateName"] for p in plates}
    chains = []
    for f in steps:
        p, g = f["properties"], f["geometry"]
        kind = KINDS[re.sub(r"[^A-Z]", "", p["STEPCLASS"].upper())]
        a, b = re.match(r"^:?([A-Z]{2})[-/\\]([A-Z]{2})", p["PLATEBOUND"].strip()).groups()
        parts = [g["coordinates"]] if g["type"] == "LineString" else g["coordinates"]
        for line in parts:
            line = [(float(q[0]), float(q[1])) for q in line]
            last = chains[-1] if chains else None
            # Not across the date line: a step that reaches it starts a line of its own.
            if last and last[0] == (kind, a, b) and math.dist(last[1][-1], line[0]) < 1e-6:
                last[1].extend(line[1:])
            else:
                chains.append([(kind, a, b), list(line)])
    used = sorted({c for (_, a, b), _ in chains for c in (a, b)})
    print("# Plate boundaries: PB2002 by Peter Bird (2003), GIS version by Hugo Ahlenius, Nordpil, ODC-By 1.0")
    print("# https://github.com/fraxen/tectonicplates made smaller with tools/data/plates.py. s subduction, c other convergent, r spreading, t transform")
    for c in used:
        print(f"@{c}|{names[c]}")
    for (kind, a, b), line in chains:
        line = thin(line)
        print(f"{kind}|{a}|{b}|" + " ".join(f"{y:.2f},{x:.2f}" for x, y in line))


main()
