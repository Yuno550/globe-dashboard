"""Counts and shapes of the candidate feeds for more countries (run in CI)."""
import json, math, re, time, urllib.request

UA = "globe-dashboard (+https://github.com/Yuno550/globe-dashboard)"


def get(url, accept="*/*"):
    t = time.time()
    req = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": accept})
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
            b = r.read()
            print(f"  GET {url} -> {r.status} {len(b)} bytes {r.headers.get('content-type')} {time.time()-t:.1f}s")
            return b
    except Exception as e:
        print(f"  GET {url} -> {e}")
        return b""


print("=====NRW paging")
for off in (0, 500, 1000, 1500):
    b = get(f"https://ogc-api.nrw.de/3dg/v1/collections/building/items?f=cityjson&bbox=6.950,50.935,6.9625,50.94333&limit=500&offset={off}", "application/city+json")
    try:
        d = json.loads(b)
        objs = d.get("CityObjects", {})
        tops = [k for k, o in objs.items() if o["type"] == "Building"]
        print("  offset", off, "buildings", len(tops), "first", tops[:2])
    except Exception as e:
        print("  offset", off, "not JSON:", e, b[-200:])

print("=====3DBAG")
api = json.loads(get("https://api.3dbag.nl/api") or b"{}")
for path, item in (api.get("paths") or {}).items():
    if path.endswith("/items"):
        for p in item.get("get", {}).get("parameters", []):
            print(" ", json.dumps(p)[:300])
b = get("https://api.3dbag.nl/collections/pand/items?bbox=121000,487000,122000,488000&limit=10")
if b:
    d = json.loads(b)
    print("  top keys", list(d.keys()))
    print("  metadata", json.dumps(d.get("metadata"))[:600])
    print("  numberMatched", d.get("numberMatched"), "numberReturned", d.get("numberReturned"), "type", d.get("type"))
    print("  links", [(l.get("rel"), l.get("href")) for l in d.get("links", [])])
    f0 = d["features"][0]
    print("  feature keys", list(f0.keys()), "type", f0.get("type"))
    lods = {}
    for f in d["features"]:
        for oid, o in f["CityObjects"].items():
            for g in o.get("geometry", []):
                lods[(o["type"], g.get("type"), g.get("lod"))] = lods.get((o["type"], g.get("type"), g.get("lod")), 0) + 1
    print("  geometry kinds", lods)
    print("  first vertices", f0["vertices"][:3])
for lim in (100, 1000, 5000):
    get(f"https://api.3dbag.nl/collections/pand/items?bbox=121000,487000,122000,488000&limit={lim}")

print("=====RD conversion check against pyproj")
try:
    from pyproj import Transformer
    tr = Transformer.from_crs("EPSG:28992", "EPSG:4326", always_xy=True)

    def rd2w(x, y):
        dX, dY = (x - 155000) * 1e-5, (y - 463000) * 1e-5
        N = (3235.65389 * dY - 32.58297 * dX**2 - 0.2475 * dY**2 - 0.84978 * dX**2 * dY - 0.0655 * dY**3 - 0.01709 * dX**2 * dY**2
             - 0.00738 * dX + 0.0053 * dX**4 - 0.00039 * dX**2 * dY**3 + 0.00033 * dX**4 * dY - 0.00012 * dX * dY)
        E = (5260.52916 * dX + 105.94684 * dX * dY + 2.45656 * dX * dY**2 - 0.81885 * dX**3 + 0.05594 * dX * dY**3 - 0.05607 * dX**3 * dY
             + 0.01199 * dY - 0.00256 * dX**3 * dY**2 + 0.00128 * dX * dY**4 + 0.00022 * dY**2 - 0.00022 * dX**2 + 0.00026 * dX**5)
        return 52.15517440 + N / 3600, 5.38720621 + E / 3600

    def w2rd(lat, lon):
        dF, dL = 0.36 * (lat - 52.15517440), 0.36 * (lon - 5.38720621)
        X = (190094.945 * dL - 11832.228 * dF * dL - 114.221 * dF**2 * dL - 32.391 * dL**3 - 0.705 * dF - 2.340 * dF**3 * dL
             - 0.608 * dF * dL**3 - 0.008 * dL**2 + 0.148 * dF**2 * dL**3)
        Y = (309056.544 * dF + 3638.893 * dL**2 + 73.077 * dF**2 - 157.984 * dF * dL**2 + 59.788 * dF**3 + 0.433 * dL
             - 6.439 * dF**2 * dL**2 - 0.032 * dF * dL + 0.092 * dL**4 - 0.054 * dF * dL**4)
        return 155000 + X, 463000 + Y

    for x, y in [(121000, 487000), (155000, 463000), (92000, 437000), (233000, 581000), (176000, 317000), (13000, 375000), (260000, 470000)]:
        lon, lat = tr.transform(x, y)
        la, lo = rd2w(x, y)
        err = math.hypot((la - lat) * 111195, (lo - lon) * 111195 * math.cos(math.radians(lat)))
        bx, by = w2rd(lat, lon)
        print(f"  rd {x},{y} -> {lat:.7f},{lon:.7f}; formula off by {err:.2f} m; back off by {math.hypot(bx-x, by-y):.2f} m")
except Exception as e:
    print("  pyproj check failed:", e)
