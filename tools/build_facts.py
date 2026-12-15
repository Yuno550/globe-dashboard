"""Builds web/data/facts.txt from Natural Earth (public domain).

One line per country:
  name|ISO3|capital|population|population year|area km2|continent|region

Population is Natural Earth's POP_EST with its POP_YEAR. Area is worked out
from the 1:50m outline on a sphere, so it is close but not official.
Run: python3 tools/build_facts.py <ne_50m_admin_0_countries.geojson> <ne_50m_populated_places_simple.geojson>
"""

import json
import math
import sys

R = 6371.0088


def ring_area(ring):
    # Area of a lon/lat ring on a sphere (km2), by the trapezoid rule on sin(lat).
    s = 0.0
    for (x1, y1), (x2, y2) in zip(ring, ring[1:] + ring[:1]):
        s += math.radians(x2 - x1) * (2 + math.sin(math.radians(y1)) + math.sin(math.radians(y2)))
    return abs(s) * R * R / 2


def area(geom):
    polys = [geom["coordinates"]] if geom["type"] == "Polygon" else geom["coordinates"]
    total = 0.0
    for poly in polys:
        total += ring_area(poly[0]) - sum(ring_area(h) for h in poly[1:])
    return total


def main():
    countries = json.load(open(sys.argv[1], encoding="utf-8"))["features"]
    places = json.load(open(sys.argv[2], encoding="utf-8"))["features"]
    caps = {}
    for f in places:
        p = f["properties"]
        if p.get("featurecla") == "Admin-0 capital":
            caps.setdefault(p.get("adm0_a3"), []).append(p["name"])
    rows = []
    for f in countries:
        p = f["properties"]
        name = p["NAME"]
        a3 = p.get("ADM0_A3")
        cap = " / ".join(sorted(set(caps.get(a3, []))))
        iso = p.get("ISO_A3_EH") if p.get("ISO_A3_EH") not in (None, "-99") else a3
        cells = [name, iso, cap, str(int(p.get("POP_EST") or 0)), str(int(p.get("POP_YEAR") or 0)),
                 str(round(area(f["geometry"]))), p.get("CONTINENT", ""), p.get("SUBREGION", "")]
        if any("|" in c or "\n" in c for c in cells):
            raise SystemExit(f"bad cell in {name}")
        rows.append("|".join(cells))
    rows.sort()
    out = "web/data/facts.txt"
    with open(out, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("\n".join(rows) + "\n")
    print(f"{len(rows)} countries, {sum(1 for r in rows if r.split('|')[2])} with a capital")


main()
