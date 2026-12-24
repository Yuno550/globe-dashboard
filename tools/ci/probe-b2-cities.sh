#!/usr/bin/env bash
# Checks the open building sources added in round 5 (cities builder) as they are
# served right now, one real 1 km square each, with the same addresses the app
# asks for (crates/server/src/footprints.rs):
# - New York City: NYC Open Data "BUILDING" footprints (5zhs-2jue), Midtown by
#   the Empire State Building. Prints how many footprints, how many carry a roof
#   height and a ground elevation, and the tallest.
# - San Francisco: DataSF "Building Footprints" (ynuv-fyni), the Financial
#   District. Same counts for gnd_min_m and hgt_median_m, and the license the
#   dataset's own metadata states.
# Exits non-zero when a square can't be fetched or holds no buildings with heights.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
fail=0

socrata() {
  # $1 label, $2 url, $3 height field, $4 ground field
  local info code
  rm -f "$D/a.json"
  info=$(curl -sS -m 120 -A "$UA" -o "$D/a.json" -w "%{http_code} bytes %{size_download} type %{content_type} time %{time_total}s" "$2" 2>"$D/err")
  echo "$1: status $info $(head -c 200 "$D/err")"
  code=${info%% *}
  # No answer (time-out, no connection), Socrata's throttle (429) or a server error is the
  # outside site being slow or down, not a broken reader: report it, don't fail the job.
  case "$code" in
    000 | 429 | 5??)
      echo "  SKIP $1: the outside site did not answer properly; not a failure"
      return
      ;;
  esac
  python3 - "$D/a.json" "$1" "$3" "$4" <<'PY' || fail=1
import json, sys
path, label, hk, gk = sys.argv[1:5]
try:
    v = json.load(open(path))
except Exception as e:
    print(f'{label}: not JSON ({e}):', open(path, 'rb').read(300))
    sys.exit(1)
feats = v.get('features') or []
def num(x):
    try:
        return float(x)
    except (TypeError, ValueError):
        return None
hs = [num(f.get('properties', {}).get(hk)) for f in feats]
gs = [num(f.get('properties', {}).get(gk)) for f in feats]
types = sorted({(f.get('geometry') or {}).get('type') for f in feats} - {None})
with_h = [h for h in hs if h and h > 0]
print(f'  {len(feats)} footprints, {len(with_h)} with {hk} > 0, {sum(g is not None for g in gs)} with {gk}; geometry {types}')
if with_h:
    print(f'  tallest {max(with_h)} ({hk}), median {sorted(with_h)[len(with_h)//2]}')
# San Francisco: towers the app stands at their highest point (the rule in footprints.rs, sf_heights).
if hk == 'hgt_median_m':
    tw = []
    for f in feats:
        p = f.get('properties', {})
        m, t, lo, hi = (num(p.get(k)) for k in ('hgt_median_m', 'hgt_maxcm', 'p2010_zminn88ft', 'p2010_zmaxn88ft'))
        if None not in (m, t, lo, hi) and m >= 50 and t / 100 > m and abs(t / 100 - (hi - lo) * 0.3048) <= 0.1 * t / 100:
            tw.append((t / 100, m, p.get('sf16_bldgid')))
    tw.sort(reverse=True)
    print(f'  {len(tw)} towers stand at their highest point; tallest (highest, median, id): {tw[:3]}')
    if not any(i == '201006.0000687' and t > 250 for t, _, i in tw):
        print('  the Transamerica Pyramid is not among them')
        sys.exit(1)
if feats:
    print('  first properties:', json.dumps(feats[0].get('properties'))[:300])
sys.exit(0 if with_h else 1)
PY
}

meta() {
  # $1 label, $2 url of the dataset's metadata
  curl -sS -m 60 -A "$UA" -o "$D/m.json" "$2" || return
  python3 - "$D/m.json" "$1" <<'PY'
import json, sys, datetime
v = json.load(open(sys.argv[1]))
lic = v.get('license') or {}
ts = v.get('rowsUpdatedAt')
when = datetime.datetime.fromtimestamp(ts, datetime.timezone.utc).date() if ts else None
print(f"  {sys.argv[2]} metadata: name={v.get('name')!r} attribution={v.get('attribution')!r} license={lic.get('name')!r} {lic.get('termsLink')!r} rows updated {when}")
PY
}

# The same pages the app asks for: the square's box plus 0.002 degrees on each side, 5000 rows a page.
# New York: square E1568908481 (the Empire State Building); San Francisco: E1533504607 (the Transamerica Pyramid).
NYC='https://data.cityofnewyork.us/resource/5zhs-2jue.geojson?$select=the_geom,doitt_id,height_roof,ground_elevation,feature_code&$where=within_box(the_geom,40.752000,-73.989500,40.739667,-73.973000)&$order=doitt_id&$limit=5000&$offset=0'
socrata "New York City (Midtown square)" "$NYC" height_roof ground_elevation
meta "NYC" "https://data.cityofnewyork.us/api/views/5zhs-2jue.json"

SF='https://data.sf.gov/resource/ynuv-fyni.geojson?$select=shape,sf16_bldgid,gnd_min_m,hgt_median_m,hgt_maxcm,p2010_zminn88ft,p2010_zmaxn88ft&$where=within_box(shape,37.802000,-122.414500,37.789667,-122.398000)&$order=sf16_bldgid&$limit=5000&$offset=0'
socrata "San Francisco (Financial District square)" "$SF" hgt_median_m gnd_min_m
meta "SF" "https://data.sf.gov/api/views/ynuv-fyni.json"

# Candidate, not in the app yet (its API answer couldn't be read from the builder's sandbox):
# City of Melbourne "2023 Building Footprints" (CC BY 4.0), Opendatasoft Explore API, one CBD box.
# Informational only: never fails the probe.
MEL='https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints/exports/geojson?where=in_bbox(geo_shape,-37.8200,144.9550,-37.8100,144.9700)&select=structure_id,footprint_type,footprint_min_elevation,footprint_max_elevation,geo_shape'
curl -sS -m 120 -A "$UA" -o "$D/mel.json" -w "Melbourne candidate: status %{http_code} bytes %{size_download} type %{content_type}\n" "$MEL" || true
python3 - "$D/mel.json" <<'PY' || true
import json, sys
try:
    v = json.load(open(sys.argv[1]))
except Exception as e:
    print('  not JSON:', e); sys.exit(0)
f = v.get('features') or []
print(f'  {len(f)} features; first properties:', json.dumps((f[0].get('properties') if f else v))[:300])
PY

rm -rf "$D"
if [ "$fail" -ne 0 ]; then
  echo "probe-b2-cities: FAILED"
  exit 1
fi
echo "probe-b2-cities: ok"
