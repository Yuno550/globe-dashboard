"""Asks the round 14 flight sources what they send now: airline routes (vradarserver/standing-data)
and airport weather and hazard areas (aviationweather.gov). Prints their own license words too."""

import csv, gzip, io, json, re, time, urllib.error, urllib.request
from collections import Counter

UA = {"User-Agent": "northern-lights/0.3 (personal dashboard)"}


def get(url, most=30_000_000):
    t = time.time()
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=60) as r:
            b = r.read(most)
            print(f"\n## {url}\n{r.status} {r.headers.get('content-type')} {len(b)} bytes in {time.time() - t:.1f} s, cache-control: {r.headers.get('cache-control')}")
            return b
    except urllib.error.HTTPError as e:
        print(f"\n## {url}\nHTTP {e.code} {e.read(200)!r}")
    except Exception as e:
        print(f"\n## {url}\nfailed: {e}")
    return b""


def words(b):
    t = re.sub(r"(?s)<(script|style).*?</\1>", " ", b.decode("utf-8", "replace"))
    return re.sub(r"\s+", " ", re.sub(r"<[^>]+>", " ", t))


def near(t, pat, n=350):
    for m in list(re.finditer(pat, t, re.I))[:6]:
        print("  ...", t[max(0, m.start() - n) : m.end() + n])


RAW = "https://raw.githubusercontent.com/vradarserver/standing-data/main/"
print(get(RAW + "README.md").decode("utf-8", "replace")[:7000])
print(get(RAW + "LICENSE").decode("utf-8", "replace")[:900])
print(get(RAW + "routes/README.md").decode("utf-8", "replace")[:6000])
print(get(RAW + "airports/README.md").decode("utf-8", "replace")[:3000])
print(get(RAW + "airlines/README.md").decode("utf-8", "replace")[:3000])
for f in ["routes/schema-01/D/DAL-all.csv", "routes/schema-01/B/BAW-all.csv", "routes/schema-01/U/UAE-all.csv", "routes/schema-01/D/DAL.csv", "routes/schema-01/Z/ZZZ-all.csv"]:
    print("\n".join(get(RAW + f).decode("utf-8-sig", "replace").splitlines()[:12]))
for f in ["airports/schema-01/E/EG.csv", "airports/schema-01/K/KJ.csv", "airlines/schema-01/airlines.csv"]:
    print("\n".join(get(RAW + f).decode("utf-8-sig", "replace").splitlines()[:5]))

AW = "https://aviationweather.gov"
t = words(get(AW + "/data/api/"))
print(t[:9000])
near(words(get("https://www.weather.gov/disclaimer")), r"public domain")
near(words(get(AW + "/about/")), r"public domain|disclaimer|copyright")
near(words(get(AW + "/help/")), r"public domain|disclaimer|copyright|cache")

b = get(AW + "/data/cache/metars.cache.csv.gz")
if b:
    x = gzip.decompress(b).decode("utf-8", "replace")
    print("unpacked", len(x), "\n" + "\n".join(x.splitlines()[:12]))
    lines = x.splitlines()
    at = next(i for i, l in enumerate(lines) if l.startswith("raw_text"))
    rows = list(csv.DictReader(io.StringIO("\n".join(lines[at:]))))
    print(len(rows), "reports;", Counter(r["flight_category"] for r in rows), Counter(r.get("metar_type") for r in rows))
    for r in rows:
        if r["station_id"] in ("KJFK", "EGLL", "RJTT", "KDEN"):
            print(json.dumps(r))
b = get(AW + "/data/cache/stations.cache.json.gz")
if b:
    d = json.loads(gzip.decompress(b))
    print(len(d), "stations, the first:", json.dumps(d[0]), "\nKJFK:", [i for i in d if i.get("icaoId") == "KJFK"])
for u in ["/api/data/airsigmet?format=json", "/api/data/isigmet?format=json", "/api/data/gairmet?format=json", "/api/data/metar?ids=KJFK,EGLL&format=json"]:
    b = get(AW + u)
    if not b:
        continue
    try:
        d = json.loads(b)
    except ValueError:
        print(b[:500])
        continue
    print(len(d), "items")
    for k in ("hazard", "airSigmetType", "geom", "geometryType", "product", "forecastHour", "severity", "qualifier", "due_to"):
        print(" ", k, Counter(str(i.get(k)) for i in d).most_common(20))
    for i in d[:3]:
        print(json.dumps(i)[:2500])
