import json, math, struct, sys, urllib.request, collections, time, gzip
UA = "northern-lights (+https://github.com/Yuno550/globe-dashboard)"
def get(u, t=40):
    try:
        r = urllib.request.urlopen(urllib.request.Request(u, headers={"User-Agent": UA, "Accept-Encoding": "gzip"}), timeout=t)
        b = r.read(); h = dict(r.headers)
        if b[:2] == b"\x1f\x8b": b = gzip.decompress(b)
        return r.status, h, b
    except urllib.error.HTTPError as e: return e.code, dict(e.headers), e.read()[:300]
    except Exception as e: return 0, {}, repr(e).encode()
for u in ["https://www.ogd.stadt-zuerich.ch/wfs/geoportal/Bauten___Blockmodell?SERVICE=WFS&REQUEST=GetCapabilities&VERSION=1.1.0"]:
    print("CITY WFS", get(u, 30)[0::2].__repr__()[:300])
for c in ["ch.swisstopo.swissbuildings3d_3_0", "ch.swisstopo.swissbuildings3d_2"]:
    s, h, b = get(f"https://data.geo.admin.ch/api/stac/v0.9/collections/{c}")
    print("STAC", c, s); print(b[:3500].decode("utf8", "replace"))
    s, h, b = get(f"https://data.geo.admin.ch/api/stac/v0.9/collections/{c}/items?bbox=8.54,47.37,8.545,47.38&limit=3")
    print("ITEMS", s); print(b[:3500].decode("utf8", "replace"))
base = "https://3d.geo.admin.ch/ch.swisstopo.swissbuildings3d.3d/v1/"
s, h, b = get(base + "tileset.json")
print("TILESET", s, len(b), h); print(b[:3000].decode("utf8", "replace"))
lat, lon = 47.3769, 8.5417
def walk(url, node, d=0):
    bv = node.get("boundingVolume", {})
    c = node.get("content") or {}
    uri = c.get("uri") or c.get("url")
    r = bv.get("region")
    if r:
        w, so, e, n = [math.degrees(x) for x in r[:4]]
        if not (w <= lon <= e and so <= lat <= n): return []
    print("  " * d, "err", node.get("geometricError"), node.get("refine"), "uri", uri, "kids", len(node.get("children", [])), json.dumps(bv)[:230], "T" if node.get("transform") else "")
    from urllib.parse import urljoin
    out = [(d, urljoin(url, uri))] if uri else []
    if uri and uri.split("?")[0].endswith(".json"):
        s, h, b = get(urljoin(url, uri)); print("   sub", s, len(b))
        if s == 200: out += walk(urljoin(url, uri), json.loads(b)["root"], d + 1)
    for k in node.get("children", []): out += walk(url, k, d + 1)
    return out
if s == 200:
    t = json.loads(b); print({k: v for k, v in t.items() if k != "root"})
    f = walk(base + "tileset.json", t["root"])
    for d, u in [x for x in f if ".json" not in x[1]][-3:]:
        s, h, b = get(u); print("TILE", u, s, len(b), b[:4], h)
        if b[:4] == b"b3dm":
            v, L, fj, fb, bj, bb = struct.unpack("<6I", b[4:28]); o = 28
            print("feature table", b[o:o+fj][:300]); print("batch table", b[o+fj+fb:o+fj+fb+bj][:3000])
            g = b[o+fj+fb+bj+bb:]
        else: g = b
        print("glb", g[:4], struct.unpack("<I", g[4:8]))
        jl = struct.unpack("<I", g[12:16])[0]; j = json.loads(g[20:20+jl])
        for k, v in j.items(): print(" ", k, len(v) if hasattr(v, "__len__") else "", json.dumps(v)[:900])
