#!/usr/bin/env bash
# Live check of the round-1 world feeds: NOAA SWPC aurora and Kp, NOAA NDBC
# buoys, USGS and GeoNet volcano alerts, GeoNet felt quakes, NOAA NWS river
# gauges in flood, Environment Agency flood warnings (England), Translink
# (South East Queensland) and Entur (Norway) vehicle positions.
# Prints status, size and item counts for each, checks each looks like the data
# the parsers expect, and exits non-zero if any feed changed shape. A feed whose
# server is out (no answer, 429 or 5xx, twice) is a SKIP; see outside.sh.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
dir=$(mktemp -d)
fail=0

get() { # name url [extra curl args...]
  local name=$1 url=$2
  shift 2
  local out="$dir/$name"
  local info try
  rm -f "$out.silent"
  for try in 1 2; do
    info=$(curl -sS -L --compressed -m 90 -A "$UA" "$@" -o "$out" -w '%{http_code} %{size_download} %{content_type}' "$url" 2>&1)
    out_now "$info" || break
    if [ "$try" = 1 ]; then echo "===== $name out ($(printf '%s' "$info" | tr '\n' ' ')), asking again in 15 s" >&2; sleep ${OUT_SLEEP:-15}; fi
  done
  out_now "$info" && printf '%s' "$info" > "$out.silent"
  echo "===== $name $info" >&2
  echo "$out"
}

check() { # name file python-check
  local name=$1 file=$2
  out_checked
  if [ -e "$file.silent" ]; then out_skip "$name" "$(cat "$file.silent")"; return; fi
  if python3 -I - "$file" <<PY
import json, sys
raw = open(sys.argv[1], 'rb').read()
text = raw.decode('utf-8', 'replace')
print(text[:600].replace("\n", " | "))
assert len(raw) < 24 * 1024 * 1024, "over the app size cap"
$3
PY
  then echo "OK $name"; else echo "FAILED $name"; fail=1; fi
}

# Counts the vehicles in a GTFS-realtime FeedMessage (entity = field 2, vehicle = field 4).
GTFS='
def varint(b, i):
    v = s = 0
    while True:
        c = b[i]; i += 1
        v |= (c & 0x7f) << s; s += 7
        if c < 0x80: return v, i
def fields(b):
    i = 0
    while i < len(b):
        k, i = varint(b, i)
        f, w = k >> 3, k & 7
        if w == 0: v, i = varint(b, i)
        elif w == 1: v = b[i:i+8]; i += 8
        elif w == 5: v = b[i:i+4]; i += 4
        elif w == 2:
            n, i = varint(b, i); v = b[i:i+n]; i += n
        else: raise ValueError("wire type %d" % w)
        yield f, v
assert not text.lstrip().lower().startswith("<"), "a web page, not protobuf"
ents = [v for f, v in fields(raw) if f == 2]
veh = sum(1 for e in ents for f, v in fields(e) if f == 4)
print("entities:", len(ents), "vehicles:", veh, "bytes:", len(raw))
# A city whose services stop overnight sends a valid but empty feed then (NIGHT_TZ names its zone).
import os, datetime, zoneinfo
tz = os.environ.get("NIGHT_TZ")
hour = datetime.datetime.now(zoneinfo.ZoneInfo(tz)).hour if tz else 12
has_header = any(f == 1 for f, v in fields(raw))
if veh == 0 and has_header and (hour < 5 or hour == 23):
    print("no vehicles at %02d h local time (%s): the services are stopped for the night" % (hour, tz))
else:
    assert veh > 0, "no vehicles"
'

f=$(get aurora "https://services.swpc.noaa.gov/json/ovation_aurora_latest.json")
check aurora "$f" '
v = json.loads(raw)
c = v["coordinates"]
print("forecast:", v.get("Forecast Time"), "cells:", len(c), "max chance:", max(x[2] for x in c))
print("cells at 10% or more:", sum(1 for x in c if x[2] >= 10))
assert len(c) > 10000 and len(c[0]) == 3
'

f=$(get kp "https://services.swpc.noaa.gov/json/planetary_k_index_1m.json")
check kp "$f" '
v = json.loads(raw)
print("rows:", len(v), "latest:", v[-1])
assert "estimated_kp" in v[-1] or "kp_index" in v[-1]
'

f=$(get buoys "https://www.ndbc.noaa.gov/data/latest_obs/latest_obs.txt")
check buoys "$f" '
rows = [l.split() for l in text.splitlines() if l and not l.startswith("#")]
print("stations:", len(rows), "with waves:", sum(1 for r in rows if len(r) > 11 and r[11] != "MM"))
assert text.startswith("#STN"), "header changed"
assert len(rows) > 100 and all(len(r) >= 19 for r in rows[:50])
'

f=$(get buoy-names "https://www.ndbc.noaa.gov/data/stations/station_table.txt")
check buoy-names "$f" '
rows = [l.split("|") for l in text.splitlines() if l and not l.startswith("#")]
print("named stations:", len(rows), "first:", rows[0][:5])
assert len(rows) > 100 and len(rows[0]) >= 5
'

f=$(get volcanoes-us "https://volcanoes.usgs.gov/vsc/api/volcanoApi/elevated")
check volcanoes-us "$f" '
v = json.loads(raw)
assert isinstance(v, list), "not a list"
print("elevated:", len(v), [(x.get("vName"), x.get("alertLevel"), x.get("colorCode")) for x in v])
for x in v:
    for k in ("vName", "lat", "long", "alertLevel", "colorCode"):
        assert k in x, k
'

f=$(get volcanoes-nz "https://api.geonet.org.nz/volcano/val" -H "Accept: application/vnd.geo+json;version=2")
check volcanoes-nz "$f" '
v = json.loads(raw)
fs = v["features"]
print("volcanoes:", len(fs), [(x["properties"]["volcanoTitle"], x["properties"]["level"]) for x in fs])
assert len(fs) > 5 and "volcanoID" in fs[0]["properties"]
'

f=$(get quakes-nz "https://api.geonet.org.nz/quake?MMI=3" -H "Accept: application/vnd.geo+json;version=2")
check quakes-nz "$f" '
v = json.loads(raw)
fs = v["features"]
print("felt quakes:", len(fs), "under M4.5:", sum(1 for x in fs if x["properties"]["magnitude"] < 4.5))
if fs: print("first:", fs[0]["properties"])
for k in ("publicID", "time", "magnitude", "mmi", "locality"):
    assert not fs or k in fs[0]["properties"], k
'

f=$(get rivers-us "https://mapservices.weather.noaa.gov/eventdriven/rest/services/water/riv_gauges/MapServer/0/query?where=status%20IN%20(%27major%27,%27moderate%27,%27minor%27)&outFields=gaugelid,status,location,waterbody,state,obstime,url,observed,units,flood,moderate,major,latitude,longitude&returnGeometry=false&f=json")
check rivers-us "$f" '
v = json.loads(raw)
assert "error" not in v, v.get("error")
fs = v["features"]
import collections
print("gauges in flood:", len(fs), dict(collections.Counter(x["attributes"]["status"] for x in fs)))
if fs: print("first:", fs[0]["attributes"])
'

f=$(get floods-uk "https://environment.data.gov.uk/flood-monitoring/id/floods")
check floods-uk "$f" '
v = json.loads(raw)
it = v["items"]
import collections
print("warnings:", len(it), dict(collections.Counter(x.get("severityLevel") for x in it)))
open(sys.argv[1] + ".area", "w").write(it[0]["floodAreaID"] if it else "")
'
if [ -s "$f.area" ]; then
  a=$(get floods-uk-area "https://environment.data.gov.uk/flood-monitoring/id/floodAreas/$(cat "$f.area")")
  check floods-uk-area "$a" '
v = json.loads(raw)["items"]
v = v[0] if isinstance(v, list) else v
print("area:", v.get("label"), v.get("lat"), v.get("long"))
assert "lat" in v and "long" in v
'
fi

f=$(get transit-seq "https://gtfsrt.api.translink.com.au/api/realtime/SEQ/VehiclePositions" -H "Accept: application/x-protobuf")
NIGHT_TZ=Australia/Brisbane check transit-seq "$f" "$GTFS"

f=$(get transit-no "https://api.entur.io/realtime/v1/gtfs-rt/vehicle-positions" -H "Accept: application/x-protobuf" -H "ET-Client-Name: personal-globedashboard")
check transit-no "$f" "$GTFS"

out_verdict probe-feeds || fail=1
echo "probe-feeds: done, fail=$fail"
exit $fail
