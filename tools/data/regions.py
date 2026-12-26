#!/usr/bin/env python3
"""Makes web/data/regions.txt from Natural Earth (public domain): the outlines used to count
what is inside a country or a US state.

One line per region, countries first:
  name|group|other names, ";" between|ring;ring;...
group is empty for a country and "US" for a state (and the District of Columbia). A ring is
"lon lat dlon dlat dlon dlat ..." in hundredths of a degree: the first corner, then the steps
to the next ones (the last corner joins the first). Holes are rings too: a place is inside
when it lies inside an odd number of them. Corners are only rounded, never thinned, so
neighbours still share the same border.

Run: python3 regions.py <ne_50m_admin_0_countries.geojson> <ne_50m_admin_1_states_provinces.geojson> <out>
"""
import json
import sys
import unicodedata

NICK = {
    "USA": ["us", "u.s", "usa", "america", "united states", "the states"],
    "GBR": ["uk", "u.k", "britain", "great britain"],
    "ARE": ["uae", "emirates"],
    "COD": ["drc", "dr congo", "congo kinshasa"],
    "COG": ["congo brazzaville", "congo"],
    "CZE": ["czech republic", "czechia"],
    "NLD": ["holland", "netherlands"],
    "CIV": ["ivory coast"],
    "MMR": ["burma"],
    "SWZ": ["swaziland"],
    "TUR": ["turkiye", "turkey"],
    "CPV": ["cape verde"],
    "MKD": ["macedonia"],
}
FIELDS = ["NAME", "NAME_LONG", "ADMIN", "NAME_EN", "BRK_NAME", "FORMAL_EN", "NAME_ALT"]


def fold(s):
    """Lower case, accents off, dashes as spaces."""
    s = unicodedata.normalize("NFKD", s.lower().replace("’", "'").replace("-", " "))
    return " ".join("".join(c for c in s if not unicodedata.combining(c)).split()).rstrip(".")


def rings(geom):
    polys = [geom["coordinates"]] if geom["type"] == "Polygon" else geom["coordinates"]
    out = []
    for ring in (r for p in polys for r in p):
        pts = []
        for x, y in (c[:2] for c in ring):
            q = (round(x * 100), round(y * 100))
            if not pts or pts[-1] != q:
                pts.append(q)
        while len(pts) > 1 and pts[0] == pts[-1]:
            pts.pop()
        if len(pts) < 3:
            continue
        cells = [*pts[0]]
        for (a, b), (c, d) in zip(pts, pts[1:]):
            cells += [c - a, d - b]
        out.append((pts, " ".join(map(str, cells))))
    return out


def inside(polys, lon, lat):
    x, y, hit = lon * 100, lat * 100, False
    for pts, _ in polys:
        for (ax, ay), (bx, by) in zip(pts, pts[1:] + pts[:1]):
            if (ay > y) != (by > y) and x < (bx - ax) * (y - ay) / (by - ay) + ax:
                hit = not hit
    return hit


def main():
    countries = json.load(open(sys.argv[1], encoding="utf-8"))["features"]
    states = json.load(open(sys.argv[2], encoding="utf-8"))["features"]
    rows, shapes = [], {}

    def add(name, group, names, geom):
        name = " ".join(name.split())
        got = rings(geom)
        if not got:
            print("too small at this scale:", name)
            return
        other = sorted({fold(n) for n in names if n} - {name.lower()})
        assert not any(c in "".join([name, *other]) for c in "|;\n"), name
        shapes[(name, group)] = got
        rows.append(f"{name}|{group}|{';'.join(other)}|{';'.join(t for _, t in got)}")

    for f in sorted(countries, key=lambda f: f["properties"]["ADMIN"]):
        p = f["properties"]
        alt = [n.strip() for k in FIELDS for n in (p.get(k) or "").replace("|", ";").split(";")]
        add(p["ADMIN"], "", alt + NICK.get(p["ADM0_A3"], []), f["geometry"])
    n = len(rows)
    for f in sorted(states, key=lambda f: f["properties"]["name"] or ""):
        p = f["properties"]
        if p.get("iso_a2") == "US" or p.get("adm0_a3") == "USA":
            add(p["name"], "US", [p["name"]], f["geometry"])
    print(n, "countries,", len(rows) - n, "US states and DC,", sum(len(r[0]) for s in shapes.values() for r in s), "corners")

    # Places whose answer nobody doubts.
    for want, group, lat, lon in [
        ("France", "", 48.86, 2.35), ("Lesotho", "", -29.6, 28.2), ("South Africa", "", -26.2, 28.05),
        ("United States of America", "", 21.31, -157.86), ("Russia", "", 66.5, -175.0), ("Fiji", "", -17.8, 178.0),
        ("Colorado", "US", 39.74, -104.99), ("Texas", "US", 29.76, -95.37), ("Alaska", "US", 61.2, -149.9),
        ("Michigan", "US", 46.55, -87.4), ("District of Columbia", "US", 38.9, -77.03),
    ]:
        got = [k[0] for k, s in shapes.items() if k[1] == group and inside(s, lon, lat)]
        assert got == [want], (want, got)
    with open(sys.argv[3], "w", encoding="utf-8", newline="\n") as fh:
        fh.write("\n".join(rows) + "\n")


main()
