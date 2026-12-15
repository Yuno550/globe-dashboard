"""Builds web/data/facts.txt from Natural Earth (public domain).

One line per country:
  name|ISO3|capital|population|population year|area km2|continent|region|other names

The other names come from the 1:110m file (NAME_LONG, ADMIN, FORMAL_EN and
similar) plus a short hand-written list of everyday names (US, UK, UAE...).

Population is Natural Earth's POP_EST with its POP_YEAR. Area is worked out
from the 1:50m outline on a sphere, so it is close but not official.
Run: python3 tools/build_facts.py <ne_50m_admin_0_countries.geojson> <ne_50m_populated_places_simple.geojson> <ne_110m_admin_0_countries.geojson>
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


EXTRA = {
    "USA": ["us", "u.s", "usa", "u.s.a", "united states", "america", "the states"],
    "GBR": ["uk", "u.k", "britain", "great britain"],
    "ARE": ["uae", "u.a.e", "emirates"],
    "COD": ["drc", "dr congo", "congo kinshasa"],
    "COG": ["congo brazzaville", "republic of the congo"],
    "KOR": ["korea", "s korea"],
    "PRK": ["n korea"],
    "CZE": ["czech republic", "czechia"],
    "RUS": ["russian federation"],
    "NLD": ["holland"],
    "CIV": ["ivory coast"],
    "MMR": ["burma"],
    "SWZ": ["swaziland"],
    "TUR": ["turkiye", "türkiye"],
    "SSD": ["south sudan"],
    "CAF": ["central african republic"],
    "BIH": ["bosnia", "bosnia and herzegovina"],
    "DOM": ["dominican republic"],
    "GNQ": ["equatorial guinea"],
    "SLB": ["solomon islands"],
    "MKD": ["macedonia"],
}


def other_names(path):
    out = {}
    for f in json.load(open(path, encoding="utf-8"))["features"]:
        p = f["properties"]
        iso = p["ISO_A3_EH"] if p.get("ISO_A3_EH") not in (None, "-99") else p["ADM0_A3"]
        keys = ["NAME", "NAME_LONG", "ADMIN", "NAME_EN", "BRK_NAME", "FORMAL_EN", "NAME_ALT", "GEOUNIT", "SOVEREIGNT"]
        out[iso] = {p[k] for k in keys if p.get(k)}
    return out


def main():
    countries = json.load(open(sys.argv[1], encoding="utf-8"))["features"]
    places = json.load(open(sys.argv[2], encoding="utf-8"))["features"]
    caps = {}
    for f in places:
        p = f["properties"]
        if p.get("featurecla") == "Admin-0 capital":
            caps.setdefault(p.get("adm0_a3"), []).append(p["name"])
    alias = other_names(sys.argv[3])
    rows = []
    for f in countries:
        p = f["properties"]
        name = p["NAME"]
        a3 = p.get("ADM0_A3")
        cap = " ".join(" / ".join(sorted(set(caps.get(a3, [])))).split())
        iso = p.get("ISO_A3_EH") if p.get("ISO_A3_EH") not in (None, "-99") else a3
        cells = [name, iso, cap, str(int(p.get("POP_EST") or 0)), str(int(p.get("POP_YEAR") or 0)),
                 str(round(area(f["geometry"]))), p.get("CONTINENT", ""), p.get("SUBREGION", "")]
        names = (alias.get(iso, set()) | set(EXTRA.get(iso, []))) - {None}
        names = {n.strip() for n in names if n.strip().lower() != name.lower() and "|" not in n and ";" not in n}
        cells.append(";".join(sorted(names, key=str.lower)))
        if any("|" in c or "\n" in c for c in cells):
            raise SystemExit(f"bad cell in {name}")
        rows.append("|".join(cells))
    rows.sort()
    out = "web/data/facts.txt"
    with open(out, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("\n".join(rows) + "\n")
    print(f"{len(rows)} countries, {sum(1 for r in rows if r.split('|')[2])} with a capital")


main()
