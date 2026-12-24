#!/usr/bin/env bash
# What candidate bike share feeds send now.
set -u
python3 -I - <<'PY'
import json, urllib.request
UA = "northern-lights (+https://github.com/Yuno550/globe-dashboard)"
def get(u):
    r = urllib.request.Request(u, headers={"User-Agent": UA, "Accept": "application/json, */*"})
    with urllib.request.urlopen(r, timeout=30) as f:
        return f.read(30_000_000)
N = "https://gbfs.nextbike.net/maps/gbfs/v2/nextbike_%s/gbfs.json"
J = "https://api.cyclocity.fr/contracts/%s/gbfs/v3/gbfs.json"
D = "https://stables.donkey.bike/api/public/gbfs/3.0/%s/gbfs.json"
C = ["https://gbfs.kappa.fifteen.eu/gbfs/3.0/mobi/en/gbfs.json", "https://gbfs.omega.fifteen.eu/gbfs/3.0/marseille/en/gbfs.json",
 "https://gbfs.theta.fifteen.eu/gbfs/3.0/helsinki/en/gbfs.json", "https://api-public.odpt.org/api/v4/gbfs/docomo-cycle-tokyo/gbfs.json",
 "https://beryl-gbfs-production.web.app/v2_2/Greater_Manchester/gbfs.json"] + [N % x for x in ("bn", "wr", "hd", "zg", "bs", "pl", "bi", "gs", "cy", "tg")] + [J % x for x in ("dublin", "lyon", "bruxelles", "luxembourg", "toyama", "vilnius")] + [D % x for x in ("donkey_copenhagen", "donkey_budapest", "donkey_reykjavik")]
for u in C:
    print("=====SYS", u)
    try:
        g = json.loads(get(u)); d = g["data"]
        fs = d.get("feeds") or next(iter(d.values()))["feeds"]
        f = {x["name"]: x["url"] for x in fs}
        print("version", g.get("version"), "langs", [] if "feeds" in d else list(d), "feeds", json.dumps(f))
        print("INFO", get(f["system_information"]).decode()[:1800])
        a, b = get(f["station_information"]), get(f["station_status"])
        ja, jb = json.loads(a), json.loads(b)
        sa, sb = ja["data"]["stations"], jb["data"]["stations"]
        print("sizes", len(a), len(b), "stations", len(sa), len(sb), "ttl", ja.get("ttl"), jb.get("ttl"), "updated", jb.get("last_updated"))
        k = "num_bikes_available" if "num_bikes_available" in sb[0] else "num_vehicles_available"
        print("vehicles", k, sum(x.get(k) or 0 for x in sb), "renting", sum(1 for x in sb if x.get("is_renting")), "virtual", sum(1 for x in sa if x.get("is_virtual_station")))
        if "vehicle_types" in f:
            t = json.loads(get(f["vehicle_types"]))["data"]["vehicle_types"]
            print("types", [(x["vehicle_type_id"], x["form_factor"], x["propulsion_type"]) for x in t][:12])
        print("SI", json.dumps(sa[:2], ensure_ascii=False)[:1500])
        print("SS", json.dumps(sb[:2], ensure_ascii=False)[:1500])
    except Exception as e:
        print("FAILED", type(e).__name__, str(e)[:200])
PY
echo "=====JCD"
curl -sSL -m 30 -o /tmp/jcd.pdf -w '%{http_code} %{content_type}\n' https://developer.jcdecaux.com/files/Open-Licence-fr.pdf
sudo apt-get install -y -qq poppler-utils >/dev/null 2>&1; pdftotext /tmp/jcd.pdf - | head -60
