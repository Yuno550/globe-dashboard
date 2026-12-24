#!/usr/bin/env bash
# One-time survey: which systems in MobilityData's public GBFS catalog state a license
# in their own system_information, and what that license is.
set -u
python3 -I - <<'PY'
import csv, io, json, urllib.request
from concurrent.futures import ThreadPoolExecutor
UA = "northern-lights (+https://github.com/Yuno550/globe-dashboard)"
def get(u):
    r = urllib.request.Request(u, headers={"User-Agent": UA, "Accept": "application/json, */*", "Client-Identifier": "northern-lights-globe"})
    with urllib.request.urlopen(r, timeout=20) as f:
        return f.read(30_000_000)
rows = list(csv.DictReader(io.StringIO(get("https://raw.githubusercontent.com/MobilityData/gbfs/master/systems.csv").decode())))
print("systems:", len(rows), "columns:", list(rows[0]))
def one(r):
    u = r.get("Auto-Discovery URL", "")
    try:
        d = json.loads(get(u))["data"]
        fs = d.get("feeds") or next(iter(d.values()))["feeds"]
        f = {x["name"]: x["url"] for x in fs}
        i = json.loads(get(f["system_information"]))["data"]
        return r, f, i, None
    except Exception as e:
        return r, {}, {}, f"{type(e).__name__} {e}"[:80]
with ThreadPoolExecutor(24) as p:
    out = list(p.map(one, rows))
print("answered:", sum(1 for x in out if not x[3]))
for r, f, i, e in out:
    lic = {k: i[k] for k in ("license_id", "license_url", "attribution_organization_name", "attribution_url") if i.get(k)}
    if ("license_id" in lic or "license_url" in lic) and "station_status" in f:
        print("LIC", r["Country Code"], "|", r["Name"], "|", r["Location"], "|", r["Auto-Discovery URL"], "|", json.dumps(lic))
for r, f, i, e in out:
    if e and r["Country Code"] in ("NO", "CA", "US", "FI", "FR"): print("ERR", r["Country Code"], r["Name"], e)
PY
