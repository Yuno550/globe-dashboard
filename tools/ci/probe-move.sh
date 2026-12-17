#!/usr/bin/env bash
# Live check for the "move" sources (ships off Norway, trains in Finland and
# the Netherlands) and the extra road camera catalogs. Prints what each
# official address sends now; exits non-zero only when a source the app
# turns on by default sends nothing usable.
set -u
UA="globe-dashboard (+https://github.com/Yuno550/globe-dashboard)"
DT="Digitraffic-User: globe-dashboard/0.3"
fail=0
mkdir -p /tmp/move

show_json() {
  python3 - "$1" <<'PY'
import json, sys
raw = open(sys.argv[1], 'rb').read()
try:
    v = json.loads(raw)
except Exception:
    print(raw[:2500].decode('utf-8', 'replace'))
    sys.exit(0)
def trim(x):
    if isinstance(x, dict):
        return {k: trim(w) for k, w in list(x.items())[:40]}
    if isinstance(x, list):
        return [trim(w) for w in x[:2]] + ([f"... {len(x)} items"] if len(x) > 2 else [])
    if isinstance(x, str):
        return x[:300]
    return x
print(json.dumps(trim(v), indent=1)[:5000])
PY
}

get() { # name url [extra curl args...]
  local name=$1 url=$2; shift 2
  local out="/tmp/move/$name"
  local code
  code=$(curl -sS -L --compressed -m 60 -A "$UA" "$@" -o "$out" -w '%{http_code} %{size_download} %{content_type}' "$url" 2>&1)
  echo "=====$name $code"
  echo "$code" | grep -q '^200 ' || return 1
  return 0
}

echo "##### Norway AIS (Kystverket open stream 153.44.253.27:5631), 20 seconds"
timeout 20 bash -c 'exec 3<>/dev/tcp/153.44.253.27/5631; cat <&3' > /tmp/move/ais.txt 2>/tmp/move/ais.err
lines=$(wc -l < /tmp/move/ais.txt)
echo "lines: $lines"; head -25 /tmp/move/ais.txt; cat /tmp/move/ais.err | head -3
grep -c 'VDM' /tmp/move/ais.txt || { echo "no AIVDM sentences"; fail=1; }
cut -d, -f1 /tmp/move/ais.txt | sed 's/.*!/!/' | sort | uniq -c | sort -rn | head

echo "##### Finland trains (Digitraffic)"
if get fi-trains "https://rata.digitraffic.fi/api/v1/train-locations/latest/" -H "$DT" -H 'Accept-Encoding: gzip'; then
  show_json /tmp/move/fi-trains
  python3 -c 'import json;v=json.load(open("/tmp/move/fi-trains"));print("trains:",len(v))'
else fail=1; fi
get fi-trains-geo "https://rata.digitraffic.fi/api/v1/train-locations.geojson/latest/" -H "$DT" && show_json /tmp/move/fi-trains-geo | head -40
get fi-live "https://rata.digitraffic.fi/api/v1/live-trains?version=0" -H "$DT" -r 0-3000 && head -c 3000 /tmp/move/fi-live; echo

echo "##### Netherlands (OVapi)"
get ovapi-readme "https://gtfs.ovapi.nl/README" && cat /tmp/move/ovapi-readme
get ovapi-nl "https://gtfs.ovapi.nl/nl/" && sed 's/<[^>]*>/ /g' /tmp/move/ovapi-nl | tr -s ' \n' | head -60
get ovapi-vp "https://gtfs.ovapi.nl/nl/vehiclePositions.pb" && ls -la /tmp/move/ovapi-vp && head -c 300 /tmp/move/ovapi-vp | strings | head

echo "##### Camera catalogs"
get qc-ckan "https://www.donneesquebec.ca/recherche/api/3/action/package_show?id=camera-de-circulation" && python3 - <<'PY'
import json
v = json.load(open('/tmp/move/qc-ckan'))['result']
print(v.get('license_id'), v.get('license_title'), v.get('organization', {}).get('title'))
for r in v.get('resources', []):
    print(r.get('format'), r.get('url'))
PY
for u in $(python3 -c "import json;[print(r['url']) for r in json.load(open('/tmp/move/qc-ckan'))['result']['resources'] if r.get('format','').lower() in ('csv','geojson')]" 2>/dev/null); do
  get qc-res "$u" && head -c 1500 /tmp/move/qc-res; echo
done
get on-ckan "https://data.ontario.ca/api/3/action/package_show?id=traffic-cameras" && python3 - <<'PY'
import json
v = json.load(open('/tmp/move/on-ckan'))['result']
print(v.get('license_id'), v.get('license_title'))
for r in v.get('resources', []):
    print(r.get('format'), r.get('url'), r.get('last_modified'))
PY
for u in $(python3 -c "import json;[print(r['url']) for r in json.load(open('/tmp/move/on-ckan'))['result']['resources']]" 2>/dev/null); do
  get on-res "$u" && head -c 2500 /tmp/move/on-res; echo
done
get mtl-ckan "https://donnees.montreal.ca/api/3/action/package_search?q=cam%C3%A9ra%20circulation&rows=5" && python3 - <<'PY'
import json
for p in json.load(open('/tmp/move/mtl-ckan'))['result']['results']:
    print(p['name'], '|', p.get('license_title'))
    for r in p.get('resources', []):
        print('   ', r.get('format'), r.get('url'))
PY
for item in c4063f200a7b4da5826e2ac86c677cf5 b90315ad1deb4985aeb3071b8baa06a1; do
  get "agol-$item" "https://www.arcgis.com/sharing/rest/content/items/$item?f=json" && python3 - "/tmp/move/agol-$item" <<'PY'
import json, sys
v = json.load(open(sys.argv[1]))
for k in ('title', 'owner', 'url', 'licenseInfo', 'accessInformation'):
    print(k, ':', str(v.get(k))[:600])
PY
done
get seattle "https://services.arcgis.com/ZOyb2t4B0UYuYNYH/arcgis/rest/services/Traffic_Cameras_CDL/FeatureServer/0/query?where=1%3D1&outFields=*&f=geojson&resultRecordCount=3" && show_json /tmp/move/seattle

echo "##### done (fail=$fail)"
exit $fail
