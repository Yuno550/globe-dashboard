#!/usr/bin/env bash
# Checks the two open sources that add undersea cables to the OpenStreetMap copy
# (crates/server/src/sources/cables.rs), as they are served right now:
# - US: NOAA's "Submarine Cables" layer, cables as drawn on its Electronic Navigational Charts.
# - Europe: EMODnet Human Activities, "actual routes" of telecom and power cables (CC BY 4.0).
#   Its "schematic routes" are never asked for: those are not EMODnet's own measured routes.
# Prints the fields, how often each value comes and one feature of each. A few requests.
# An outside site that is out prints SKIP (tools/ci/outside.sh); a wrong answer fails.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
fail=0

show() { python3 -I - "$1" <<'PY'
import collections, json, sys
v = json.load(open(sys.argv[1]))
if v.get('error'):
    sys.exit(f"  the layer answered an error: {v['error']}")
fs = v.get('features') or []
print(f"  {len(fs)} features, matched {v.get('numberMatched')}, more: {v.get('exceededTransferLimit') or (v.get('properties') or {}).get('exceededTransferLimit')}, crs {v.get('crs')}")
vals = collections.defaultdict(collections.Counter)
kinds, pts, box = collections.Counter(), 0, [999, 999, -999, -999]
def walk(c):
    global pts
    if c and isinstance(c[0], (int, float)):
        pts += 1
        box[0], box[1], box[2], box[3] = min(box[0], c[0]), min(box[1], c[1]), max(box[2], c[0]), max(box[3], c[1])
    else:
        for x in c or []:
            walk(x)
for f in fs:
    g = f.get('geometry') or {}
    kinds[g.get('type')] += 1
    walk(g.get('coordinates') or [])
    for k, x in (f.get('properties') or {}).items():
        vals[k][str(x)[:60]] += 1
print('  shapes', dict(kinds), 'points', pts, 'box (lon, lat first)', [round(x, 2) for x in box])
for k, c in vals.items():
    print(f'  {k}: {len(c)} values, most often {c.most_common(8)}')
if fs:
    f = min(fs, key=lambda f: len(json.dumps(f)))
    print('  one:', json.dumps(f)[:900])
sys.exit(0 if fs else 1)
PY
}

NOAA='https://gis.ngdc.noaa.gov/arcgis/rest/services/GulfDataAtlas/ShippingAndNavigation/MapServer/1'
echo "--- NOAA charted submarine cables: the layer's own words"
if out_get "$D/i" "NOAA layer page" -sSL -m 60 -A "$UA" "$NOAA?f=json"; then
  python3 -I -c "import json,sys;d=json.load(open(sys.argv[1]));print({k:d.get(k) for k in ('name','description','copyrightText','maxRecordCount','advancedQueryCapabilities')})" "$D/i" || fail=1
fi
echo "--- NOAA charted submarine cables: how many, and the first page"
if out_get "$D/n" "NOAA count" -sSL -m 60 -A "$UA" "$NOAA/query?where=1%3D1&returnCountOnly=true&f=json"; then head -c 200 "$D/n"; echo; fi
if out_get "$D/a" "NOAA cables" -sSL -m 120 -A "$UA" "$NOAA/query?where=1%3D1&outFields=OBJECTID,scaleband,description,effectivedate&orderByFields=OBJECTID&outSR=4326&geometryPrecision=4&maxAllowableOffset=0.003&resultRecordCount=1000&f=geojson"; then
  show "$D/a" || fail=1
fi
for t in shomcables sigcables bshcontiscables cicacables maltacables ukfibrecables pcablesshom pcablesbshcontis pcablesnve; do
  echo "--- EMODnet $t"
  if out_get "$D/$t" "EMODnet $t" -sSL -m 120 -A "$UA" "https://ows.emodnet-humanactivities.eu/wfs?service=WFS&version=2.0.0&request=GetFeature&typeNames=emodnet:$t&outputFormat=application/json&srsName=EPSG:4326"; then
    show "$D/$t" || fail=1
  fi
  sleep 1
done
out_verdict probe-cables || fail=1
echo "probe-cables: $([ $fail = 0 ] && echo ok || echo FAILED)"
exit $fail
