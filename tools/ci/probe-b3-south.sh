#!/usr/bin/env bash
# Round 5, b3-south: checks the Hong Kong building source live (the Lands Department's
# "Building" layer on the CSDI Portal's WFS), so the reader in
# crates/server/src/opencity_hk.rs is checked against the real answer.
# Prints what it found; exits non-zero when the layer can't be read or has no heights.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
WFS="https://portal.csdi.gov.hk/server/services/common/landsd_rcd_1637211194312_35158/MapServer/WFSServer"
Q="service=WFS&version=2.0.0&request=GetFeature&typeNames=csdi:Building&outputFormat=GeoJSON&srsName=EPSG:4326"
mkdir -p /tmp/b3s
fail=0
# The app's own square over Central (E-grid, 30" by 45"), and a short paging check.
BOX="22.275000,114.150000,22.283333,114.162500,urn:ogc:def:crs:EPSG::4326"
echo "=====HK square over Central"
start=$(date +%s)
info=$(curl -sS -m 120 -A "$UA" -o /tmp/b3s/sq.json -w '%{http_code} bytes %{size_download} type %{content_type}' \
  "$WFS?$Q&bbox=$BOX&count=2000&startIndex=0" 2>/tmp/b3s/err)
echo "status $info $(head -c 200 /tmp/b3s/err)"
echo "took $(( $(date +%s) - start ))s"
# No answer (time-out, no connection), too many requests or a server error is the outside
# site being slow or down, not a broken reader: report it and stop without failing the job.
case "${info%% *}" in
  000 | 429 | 5??)
    echo "SKIP: the CSDI Portal did not answer properly; not a failure"
    exit 0
    ;;
esac
python3 - <<'PY' || fail=1
import json, sys
d = json.load(open('/tmp/b3s/sq.json'))
f = d.get('features', [])
print('features', len(f), 'crs', d.get('crs'))
if not f:
    sys.exit('no buildings in central Hong Kong')
p = f[0]['properties']
print('first', {k: p.get(k) for k in ('OBJECTID', 'BuildingNameEN', 'BuildingBlockType', 'Status', 'BaseHeight', 'TopHeight', 'Storeys')})
print('geometry', f[0]['geometry']['type'], str(f[0]['geometry']['coordinates'])[:120])
with_h = [x for x in f if isinstance(x['properties'].get('BaseHeight'), (int, float)) and isinstance(x['properties'].get('TopHeight'), (int, float))]
print('with both heights', len(with_h))
from collections import Counter
print('status', Counter(x['properties'].get('Status') for x in f).most_common(5))
print('block types', Counter(x['properties'].get('BuildingBlockType') for x in f).most_common(8))
tops = sorted(x['properties']['TopHeight'] for x in with_h)
print('top heights min/median/max', tops[0], tops[len(tops)//2], tops[-1])
c = f[0]['geometry']['coordinates']
while isinstance(c[0], list):
    c = c[0]
lon, lat = c[0], c[1]
print('first point lon,lat', lon, lat)
if not (113.8 < lon < 114.5 and 22.1 < lat < 22.6):
    sys.exit('coordinates are not longitude, latitude in Hong Kong')
if len(with_h) < len(f) // 2:
    sys.exit('most buildings have no heights')
PY
echo "=====paging (count 3, startIndex 0 and 3)"
for s in 0 3; do
  info=$(curl -sS -m 60 -A "$UA" -o /tmp/b3s/page.json -w '%{http_code}' "$WFS?$Q&bbox=$BOX&count=3&startIndex=$s" 2>/tmp/b3s/err)
  case "$info" in
    000 | 429 | 5??) echo "SKIP page $s: the CSDI Portal did not answer properly ($info $(head -c 200 /tmp/b3s/err)); not a failure"; continue ;;
  esac
  python3 -c "import json,sys;d=json.load(open(sys.argv[1]));print([x['properties'].get('OBJECTID') for x in d.get('features',[])])" /tmp/b3s/page.json || fail=1
done
exit $fail
