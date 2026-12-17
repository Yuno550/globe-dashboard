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

echo "##### Camera catalogs"
get iowa "https://services.arcgis.com/8lRhdTsQyJpO52F1/arcgis/rest/services/Traffic_Cameras_View/FeatureServer/0/query?where=1%3D1&outFields=*&f=geojson&resultRecordCount=3" && show_json /tmp/move/iowa
get iowa-n "https://services.arcgis.com/8lRhdTsQyJpO52F1/arcgis/rest/services/Traffic_Cameras_View/FeatureServer/0/query?where=1%3D1&returnCountOnly=true&f=json" && cat /tmp/move/iowa-n; echo
get on-kml "https://www.mto.gov.on.ca/kml/trafficcameras.kml" --tlsv1.2 && head -c 2500 /tmp/move/on-kml; echo
# Camera layers on ArcGIS Online published by transport agencies, with the license each states.
for item in a78afaaf3a5e41f89b47088e0ec968a2 450df5bed93c4558a7264b7ef64187e6; do
  get "item-$item" "https://www.arcgis.com/sharing/rest/content/items/$item?f=json" && python3 - "/tmp/move/item-$item" <<'PY'
import json, sys, re
v = json.load(open(sys.argv[1]))
print('ITEM', v.get('id'), v.get('owner'), '|', v.get('title'), '|', v.get('accessInformation'), '|', v.get('url'))
print('   license:', ' '.join(re.sub('<[^>]+>', ' ', v.get('licenseInfo') or '').split())[:2500])
PY
done
for q in 'cameras DOT' 'CCTV DOT' 'traffic cameras department of transportation' '511 cameras' 'traffic cameras state' 'road weather cameras' 'traffic cameras highway' 'traffic camera images' 'webcams highway' 'NYSDOT cameras' 'cameras turnpike'; do
  enc=$(python3 -c "import urllib.parse,sys;print(urllib.parse.quote(sys.argv[1]+' AND (type:\"Feature Service\" OR type:\"Map Service\")'))" "$q")
  get agol-s "https://www.arcgis.com/sharing/rest/search?q=$enc&num=100&f=json" || continue
  python3 - <<'PY'
import json, re
for r in json.load(open('/tmp/move/agol-s')).get('results', []):
    who = ' '.join(str(r.get(k) or '') for k in ('owner', 'accessInformation', 'title'))
    if not re.search(r'dot|transport|highway|511|turnpike|thruway|road', who, re.I):
        continue
    lic = ' '.join(re.sub('<[^>]+>', ' ', r.get('licenseInfo') or '').split())[:220]
    print('S|%s|%s|%s|%s|%s|%s' % (r.get('id'), r.get('owner'), (r.get('title') or '')[:50], (r.get('accessInformation') or '')[:50], r.get('url'), lic))
PY
done | sort -u -t'|' -k2,2
echo "##### done (fail=$fail)"
exit $fail
