import json, re, io, zipfile, urllib.request, collections, time
UA = "northern-lights (+https://github.com/Yuno550/globe-dashboard)"
def req(u, m="GET", hd={}):
    r = urllib.request.urlopen(urllib.request.Request(u, headers={"User-Agent": UA, **hd}, method=m), timeout=120)
    return r.status, dict(r.headers), r.read()
C = "https://data.geo.admin.ch/api/stac/v0.9/collections/ch.swisstopo.swissbuildings3d_3_0/items"
got = None
for name, la, lo in [("Zurich", 47.372, 8.541), ("Bern", 46.948, 7.447), ("Geneva", 46.204, 6.143), ("Basel", 47.557, 7.588), ("Lausanne", 46.52, 6.633), ("Zermatt", 46.02, 7.749), ("Lugano", 46.004, 8.951), ("Chur", 46.85, 9.532), ("Konstanz DE", 47.68, 9.17)]:
    u = f"{C}?bbox={lo-.0005:.4f},{la-.0005:.4f},{lo+.0005:.4f},{la+.0005:.4f}&limit=100"
    s, h, b = req(u); v = json.loads(b); print("==", name, s, len(b), [l["rel"] for l in v["links"]], v["features"][0]["links"][0]["rel"] if v["features"] else "")
    for f in v["features"]:
        print("  ", f["id"], f["properties"].get("datetime"), f["bbox"], [k.split("_2056_5728.")[-1] for k in f["assets"]])
        for k, a in f["assets"].items():
            if "citygml" in k and "full" not in f["id"]:
                s2, h2, _ = req(a["href"], "HEAD"); print("      ", a["href"], h2.get("Content-Length"), h2.get("Accept-Ranges"))
                if name == "Zurich": got = a["href"]
if got:
    t = time.time(); s, h, b = req(got); print("ZIP", got, len(b), time.time() - t)
    z = zipfile.ZipFile(io.BytesIO(b))
    for i in z.infolist(): print("   ", i.filename, i.file_size, i.compress_type)
    n = max(z.infolist(), key=lambda i: i.file_size); t = z.read(n).decode("utf8", "replace")
    print(t[:2500]); print("newlines", t.count("\n"))
    print("tags", collections.Counter(re.findall(r"<([A-Za-z0-9_]+:[A-Za-z0-9_]+)", t)).most_common(70))
    print("srs", collections.Counter(re.findall(r'srsName="([^"]*)"', t)).most_common(5), collections.Counter(re.findall(r'srsDimension="([^"]*)"', t)))
    print("objektart", collections.Counter(re.findall(r'name="OBJEKTART"[^>]*>\s*<gen:value>([^<]*)', t)).most_common(30))
    i = t.find("<bldg:Building"); print(t[i:i+7000])
    big = [m.start() for m in re.finditer("<bldg:Building ", t)]; print("buildings", len(big))
    for a in big[len(big)//2:len(big)//2+1]:
        e = t.find("</bldg:Building>", a); print("BLOCK", e - a); print(t[a:min(e+17, a+9000)])
