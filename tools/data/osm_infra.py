#!/usr/bin/env python3
"""Makes web/data/cables.txt and web/data/datacenters.txt from OpenStreetMap (ODbL 1.0).

The app ships this copy and never asks Overpass for the world itself: the public Overpass
server's own guide counts "Setting up an app for more than just OSM mappers and relying on
the public instances as backend" as a problem. Run this by hand now and then (two queries,
a few seconds of server time each):

    python3 tools/data/osm_infra.py web/data

or on answers saved earlier: osm_infra.py web/data cables.json datacenters.json
"""
import collections
import json
import math
import sys
import time
import urllib.parse
import urllib.request

API = "https://overpass-api.de/api/interpreter"
UA = "northern-lights/0.3 (personal dashboard)"
CABLES = """[out:json][timeout:170][maxsize:268435456];(
way["communication"="line"]["submarine"="yes"];way["communication"="line"]["location"="underwater"];
way["telecom"="line"]["submarine"="yes"];way["seamark:type"="cable_submarine"];
way["power"="cable"]["submarine"="yes"];way["power"="cable"]["location"="underwater"];);out tags geom;"""
CENTERS = """[out:json][timeout:170][maxsize:268435456];(
nwr["telecom"="data_center"];nwr["building"="data_center"];);out tags center;"""

# Joined pieces shorter than this together (river and harbour crossings) are left out.
MIN_KM = 10.0
# Bends smaller than this many degrees (about 300 m) are straightened.
BEND = 0.003


def ask(query):
    req = urllib.request.Request(API, urllib.parse.urlencode({"data": query}).encode(), {"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=220) as r:
        return json.load(r)


def km(line):
    total = 0.0
    for (a, b), (c, d) in zip(line, line[1:]):
        east = math.radians((d - b + 540) % 360 - 180) * math.cos(math.radians((a + c) / 2))
        total += 6371 * math.hypot(east, math.radians(c - a))
    return total


def thin(line):
    """Douglas-Peucker in plain degrees, longitude scaled by latitude."""
    keep = {0, len(line) - 1}
    todo = [(0, len(line) - 1)]
    while todo:
        i, j = todo.pop()
        (la0, lo0), (la1, lo1) = line[i], line[j]
        s = math.cos(math.radians(la0))
        dx, dy = (lo1 - lo0) * s, la1 - la0
        n = dx * dx + dy * dy
        far, at = 0.0, None
        for k in range(i + 1, j):
            x, y = (line[k][1] - lo0) * s, line[k][0] - la0
            t = max(0.0, min(1.0, (x * dx + y * dy) / n)) if n else 0.0
            d = math.hypot(x - t * dx, y - t * dy)
            if d > far:
                far, at = d, k
        if far > BEND:
            keep.add(at)
            todo += [(i, at), (at, j)]
    return [line[k] for k in sorted(keep)]


def words(s, n=70):
    s = " ".join(str(s or "").replace("|", "/").split())
    return s if len(s) <= n else s[: n - 1] + "…"


def kind(t):
    cat = t.get("seamark:cable_submarine:category", "")
    if t.get("power") or cat in ("power", "transmission"):
        return "p"
    if t.get("communication") or t.get("telecom") or cat in ("telephone", "telegraph", "optical", "fibre_optic", "fiber_optic"):
        return "t"
    return "u"


def rough(t):
    said = " ".join(t.get(k, "") for k in ("note", "comment", "fixme")).lower()
    return any(w in said for w in ("speculative", "approximate", "estimated", "geschätzt", "precise location is not known", "exact position"))


def gone(t):
    return t.get("disused") == "yes" or t.get("abandoned") == "yes" or t.get("seamark:status") == "not_in_use" or t.get("seamark:cable_submarine:category") == "mooring"


def cables(answer):
    ways = []
    for e in answer["elements"]:
        t = e.get("tags", {})
        g = [(round(p["lat"], 4), round(p["lon"], 4)) for p in e.get("geometry", []) if p]
        if len(g) > 1 and not gone(t):
            ways.append((e["id"], t, g))
    # Long cables are mapped in pieces: measure what is joined end to end, so none gets a gap.
    up = list(range(len(ways)))

    def root(i):
        while up[i] != i:
            up[i] = up[up[i]]
            i = up[i]
        return i

    ends = {}
    for i, (_, _, g) in enumerate(ways):
        for p in (g[0], g[-1]):
            up[root(i)] = root(ends.setdefault(p, i))
    size = collections.Counter()
    for i, (_, _, g) in enumerate(ways):
        size[root(i)] += km(g)
    rows = []
    for i, (wid, t, g) in enumerate(ways):
        if size[root(i)] < MIN_KM:
            continue
        name = words(t.get("name") or t.get("seamark:name") or t.get("seamark:cable_submarine:name"))
        line = " ".join(f"{a:.3f},{b:.3f}" for a, b in thin(g))
        rows.append((wid, "|".join([kind(t) + ("~" if rough(t) else ""), str(wid), name, words(t.get("operator")), line])))
    return [r for _, r in sorted(rows)]


def centers(answer):
    rows = []
    for e in answer["elements"]:
        t = e.get("tags", {})
        c = e.get("center", e)
        if "lat" not in c or gone(t):
            continue
        name, op = words(t.get("name")), words(t.get("operator"))
        rows.append((e["type"], e["id"], f'{e["type"][0]}{e["id"]}|{name}|{op}|{c["lat"]:.4f}|{c["lon"]:.4f}'))
    return [r[2] for r in sorted(rows)]


def main():
    out = sys.argv[1]
    if len(sys.argv) > 2:
        got = [json.load(open(p, encoding="utf-8")) for p in sys.argv[2:4]]
    else:
        got = [ask(CABLES)]
        time.sleep(45)
        got.append(ask(CENTERS))
    for answer, rows, name, what in ((got[0], cables, "cables", "kind (t telecom, p power, u not said; ~ route is approximate)|way id|name|operator|lat,lon ..."), (got[1], centers, "datacenters", "id (n node, w way, r relation)|name|operator|lat|lon")):
        if answer.get("remark"):
            sys.exit(f"Overpass did not finish: {answer['remark']}")
        lines = rows(answer)
        at = answer["osm3s"]["timestamp_osm_base"][:10]
        with open(f"{out}/{name}.txt", "w", encoding="utf-8", newline="\n") as f:
            f.write(f"# © OpenStreetMap contributors, ODbL 1.0 (https://opendatacommons.org/licenses/odbl/1-0/), https://www.openstreetmap.org/copyright. A simplified selection, under the same license.\n# {what}\n# as of {at}\n")
            f.write("\n".join(lines) + "\n")
        print(name, len(lines), "rows, as of", at)


if __name__ == "__main__":
    main()
