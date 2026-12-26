"""Counts for probe-r13-buildings.sh: `berlin <tile zips>` `bh <GeoJSON pages>` or `plateau <catalog>`."""
import json
import math
import re
import sys
import zipfile


def utm33(lat, lon):
    """ETRS89 / UTM 33N by Snyder's series (a second formula, not the app's)."""
    a, f = 6378137.0, 1 / 298.257222101
    e2 = f * (2 - f)
    p, ep = math.radians(lat), e2 / (1 - e2)
    n = a / math.sqrt(1 - e2 * math.sin(p) ** 2)
    t, c, d = math.tan(p) ** 2, ep * math.cos(p) ** 2, math.radians(lon - 15) * math.cos(p)
    m = a * ((1 - e2 / 4 - 3 * e2**2 / 64 - 5 * e2**3 / 256) * p - (3 * e2 / 8 + 3 * e2**2 / 32 + 45 * e2**3 / 1024) * math.sin(2 * p)
             + (15 * e2**2 / 256 + 45 * e2**3 / 1024) * math.sin(4 * p) - 35 * e2**3 / 3072 * math.sin(6 * p))
    x = 0.9996 * n * (d + (1 - t + c) * d**3 / 6) + 5e5
    return x, 0.9996 * (m + n * math.tan(p) * (d * d / 2 + (5 - t + 9 * c + 4 * c * c) * d**4 / 24))


def square(la0, lo0):
    """True for a UTM point inside the 30 by 45 arcsecond square from (la0, lo0)."""
    ox, oy = utm33(la0, lo0)
    nx, ny = utm33(la0 + 1 / 120, lo0)
    ex, ey = utm33(la0, lo0 + 1 / 80)
    u, v = (ex - ox, ey - oy), (nx - ox, ny - oy)
    k = u[0] * v[1] - u[1] * v[0]

    def inside(q):
        dx, dy = q[0] - ox, q[1] - oy
        return 0 <= (dx * v[1] - dy * v[0]) / k < 1 and 0 <= (u[0] * dy - u[1] * dx) / k < 1

    return inside


def berlin(files):
    every, ids = [], []
    for f in files:
        z = zipfile.ZipFile(f)
        n0 = len(every)
        ends = []
        for m in z.namelist():
            if not m.lower().endswith((".gml", ".xml")):
                continue
            t = z.read(m).decode("utf-8", "replace")
            ends.append(t.rstrip()[-20:])
            for b in re.findall(r"<bldg:Building .*?</bldg:Building>", t, re.S):
                ids.append((re.search(r'gml:id="([^"]*)', b) or [0, ""])[1])
                b = re.sub(r"<bldg:(GroundSurface|lod1Solid|lod0FootPrint|lod0RoofEdge|lod2TerrainIntersection)\b.*?</bldg:\1>", "", b, flags=re.S)
                pts = []
                for r in re.findall(r"<gml:LinearRing.*?<gml:posList[^>]*>([^<]*)", b, re.S):
                    c = [float(x) for x in r.split()]
                    r = [tuple(c[i:i + 3]) for i in range(0, len(c) - 2, 3)]
                    pts += r[:-1] if len(r) > 1 and r[0] == r[-1] else r
                if pts:
                    zs = [p[2] for p in pts]
                    every.append((sum(p[0] for p in pts) / len(pts), sum(p[1] for p in pts) / len(pts), min(zs), max(zs),
                                  max(p[0] for p in pts) - min(p[0] for p in pts), max(p[1] for p in pts) - min(p[1] for p in pts)))
        print(f"  {f.rsplit('/', 1)[-1]}: {len(every) - n0} buildings, the file ends {ends}")
    s, w = 17101 / 120 - 90, 15470 / 80 - 180
    here = [b for b in every if square(s, w)(b)]
    once = {}
    for b in here:
        once.setdefault(tuple(round(v * 2) for v in b[:4]), []).append(b)
    print(f"  all four tiles: {len(every)} buildings, {len(set(ids))} different ids")
    print(f"  Berlin square E1710115470: {len(here)} buildings centred in it, {len(once)} different middles and heights")
    print("  the ones that share both (width and depth, m):", [[f"{b[4]:.1f}x{b[5]:.1f}" for b in v] for v in once.values() if len(v) > 1])
    moved = []
    for dy in (0, 0.0005, 0.001):
        for dx in (0, 0.0007, 0.0014):
            moved.append(sum(map(square(s + dy, w + dx), every)))
    print(f"  the same square moved up to 110 m north and 95 m east: {moved}")
    if len(set(moved)) < 5:
        sys.exit("  the counts stop at one number: something caps them")


def bh(files):
    fs = [f for p in files for f in json.load(open(p))["features"]]
    rows = []
    for f in fs:
        p = f["properties"]
        g, m = p.get("COTA_MIN_MDT") or 0, p.get("ALT_EST_MODAMDE_MINMDT") or 0
        if p.get("OBSERVACAO_MODAMDE_MINMDT") or g < 500 or m < 0.5 or not p.get("MEDIA_MDE"):
            continue
        rows.append((p["AREA"], m, p["MEDIA_MDE"] - g, p["COTA_MAX_MDE"] - g, p.get("DESVIO_PADRAO_MDE") or 0, p["COTA_MIN_MDE"] - g, f))
    print(f"  {len(fs)} buildings, {len(rows)} with heights the city vouches for")
    print("  properties:", sorted(fs[0]["properties"]))
    low = [r for r in rows if r[3] - r[1] >= 15]
    # At least this share of the footprint stands above half way between the most common
    # height and the highest point, whatever its shape: mean <= share * top + (1 - share) * half.
    share = lambda r: (r[2] - (r[1] + r[3]) / 2) / (r[3] - (r[1] + r[3]) / 2)
    most = [r for r in low if share(r) >= 0.5]
    print(f"  {len(low)} whose highest point is 15 m or more above the height drawn; {len([r for r in low if r[2] - r[1] >= 5])} whose mean is 5 m or more above it; {len(most)} where at least half the footprint surely stands in the upper half")
    print("  area m2, drawn, mean, highest, deviation, lowest (m above ground), sure share above half way, id:")
    for r in sorted(low, key=lambda r: r[1] - r[2])[:40]:
        print("   ", *(f"{v:.1f}" for v in r[:6]), f"{share(r):.2f}", r[6]["properties"]["ID_EDIF"])
    for r in sorted(low, key=lambda r: r[1] - r[2])[:2] + most[:2]:
        print("  sample:", json.dumps(r[6], ensure_ascii=False)[:2500])


def plateau(files):
    files_of = {}
    for c in json.load(open(files[0])).get("cities") or []:
        for f in (c.get("files") or {}).get("bldg") or []:
            files_of.setdefault((c["cityCode"], c["year"], f["code"]), []).append(f["url"].rsplit("/", 1)[-1])
    more = {k: v for k, v in files_of.items() if len(v) > 1}
    print(f"  {len(files_of)} city squares, {len(more)} with more than one file: {list(more.items())[:4]}")


{"berlin": berlin, "bh": bh, "plateau": plateau}[sys.argv[1]](sys.argv[2:])
