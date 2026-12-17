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
date -u
(timeout 45 bash -c 'exec 3<>/dev/tcp/153.44.253.27/5631 && echo connected >&2 && cat <&3') > /tmp/move/ais.txt 2>/tmp/move/ais.err
echo "exit: $?"; cat /tmp/move/ais.err | head -5
timeout 15 nc -vz 153.44.253.27 5631 2>&1 | head -3
lines=$(wc -l < /tmp/move/ais.txt); wc -c /tmp/move/ais.txt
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
get iowa "https://services.arcgis.com/8lRhdTsQyJpO52F1/arcgis/rest/services/Traffic_Cameras_View/FeatureServer/0/query?where=1%3D1&outFields=*&f=geojson&resultRecordCount=3" && show_json /tmp/move/iowa
get iowa-n "https://services.arcgis.com/8lRhdTsQyJpO52F1/arcgis/rest/services/Traffic_Cameras_View/FeatureServer/0/query?where=1%3D1&returnCountOnly=true&f=json" && cat /tmp/move/iowa-n; echo
get on-kml "https://www.mto.gov.on.ca/kml/trafficcameras.kml" --tlsv1.2 && head -c 2500 /tmp/move/on-kml; echo
# Official camera layers on ArcGIS Online, with the license each publisher states.
for q in 'title:"traffic cameras"' 'title:"traffic camera"' 'title:cctv' 'title:"road cameras"' 'title:webcams' 'title:"camera locations"'; do
  enc=$(python3 -c "import urllib.parse,sys;print(urllib.parse.quote(sys.argv[1]+' AND (type:\"Feature Service\" OR type:\"Map Service\")'))" "$q")
  for start in 1 101; do
    get agol-search "https://www.arcgis.com/sharing/rest/search?q=$enc&num=100&start=$start&f=json" || continue
    python3 - <<'PY'
import json, re
v = json.load(open('/tmp/move/agol-search'))
for r in v.get('results', []):
    lic = re.sub('<[^>]+>', ' ', r.get('licenseInfo') or '')
    lic = ' '.join(lic.split())[:160]
    print('AGOL|%s|%s|%s|%s|%s' % (r.get('id'), r.get('owner'), (r.get('title') or '')[:60], r.get('url'), lic))
PY
  done
done | sort -u -t'|' -k2,2 | grep -iE 'creative|public domain|cc0|cc by|open (data|government)|licen' | head -150
echo "##### done (fail=$fail)"
exit $fail
