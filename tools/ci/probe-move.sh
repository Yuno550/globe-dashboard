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
(timeout 120 bash -c 'exec 3<>/dev/tcp/153.44.253.27/5631 && echo connected >&2 && cat <&3') > /tmp/move/ais.txt 2>/tmp/move/ais.err
echo "exit: $?"; cat /tmp/move/ais.err | head -5
timeout 15 nc -vz 153.44.253.27 5631 2>&1 | head -3
timeout 15 nc -vz 153.44.253.27 443 2>&1 | head -3
ip -4 route | head -3; curl -s -m 10 https://api.ipify.org; echo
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
get fi-live "https://rata.digitraffic.fi/api/v1/live-trains?version=0" -H "$DT" && python3 - <<'PY'
import json
v = json.load(open('/tmp/move/fi-live'))
print('live trains:', len(v), 'running:', sum(1 for t in v if t.get('runningCurrently')))
t = v[0]
print({k: t[k] for k in t if k != 'timeTableRows'})
PY

echo "##### Netherlands (OVapi)"
get ovapi-readme "https://gtfs.ovapi.nl/README" && cat /tmp/move/ovapi-readme
get ovapi-nl "https://gtfs.ovapi.nl/nl/" && sed 's/<[^>]*>/ /g' /tmp/move/ovapi-nl | tr -s ' \n' | head -60
get ovapi-vp "https://gtfs.ovapi.nl/nl/vehiclePositions.pb" && ls -la /tmp/move/ovapi-vp && head -c 300 /tmp/move/ovapi-vp | strings | head

echo "##### Camera catalogs"
get iowa "https://services.arcgis.com/8lRhdTsQyJpO52F1/arcgis/rest/services/Traffic_Cameras_View/FeatureServer/0/query?where=1%3D1&outFields=*&f=geojson&resultRecordCount=3" && show_json /tmp/move/iowa
get iowa-n "https://services.arcgis.com/8lRhdTsQyJpO52F1/arcgis/rest/services/Traffic_Cameras_View/FeatureServer/0/query?where=1%3D1&returnCountOnly=true&f=json" && cat /tmp/move/iowa-n; echo
get on-kml "https://www.mto.gov.on.ca/kml/trafficcameras.kml" --tlsv1.2 && head -c 2500 /tmp/move/on-kml; echo
# Camera layers found on ArcGIS Online with a stated open license: first records and fields.
layer() { # name layer-url
  get "lay-$1" "$2/query?where=1%3D1&outFields=*&f=json&resultRecordCount=2&outSR=4326" && python3 - "/tmp/move/lay-$1" <<'PY'
import json, sys
v = json.load(open(sys.argv[1]))
print('fields:', [f['name'] for f in v.get('fields', [])])
for ft in v.get('features', [])[:2]:
    print(json.dumps(ft)[:900])
PY
  get "cnt-$1" "$2/query?where=1%3D1&returnCountOnly=true&f=json" && cat "/tmp/move/cnt-$1"; echo
}
layer illinois "https://services2.arcgis.com/aIrBD8yn1TDTEXoz/arcgis/rest/services/TrafficCamerasTM_Public/FeatureServer/0"
layer dc "https://maps2.dcgis.dc.gov/dcgis/rest/services/DCGIS_DATA/Transportation_Sensors_WebMercator/MapServer/93"
layer siouxfalls "https://gis.siouxfalls.gov/arcgis/rest/services/Data/Traffic/MapServer/8"
layer surrey "https://services5.arcgis.com/YRpe0VKTJytZSSIB/arcgis/rest/services/Traffic%20Cameras/FeatureServer/0"
layer york "https://ww8.yorkmaps.ca/arcgis/rest/services/OpenData/Traffic/MapServer/0"
layer caltrans-gis "https://gisdata.dot.ca.gov/arcgis/rest/services/CHhighway/CCTV/FeatureServer/0"
layer saintjohn "https://services.arcgis.com/DLk7hgTJeJILuEBg/arcgis/rest/services/Webcams/FeatureServer/0"
layer moncton "https://services1.arcgis.com/E26PuSoie2Y7bbyI/arcgis/rest/services/Webcams/FeatureServer/0"
layer kingston "https://services1.arcgis.com/5GRYvurYYUwAecLQ/arcgis/rest/services/Webcams/FeatureServer/0"
for item in c4063f200a7b4da5826e2ac86c677cf5 8a885da23dfb46caaa1827ad920fb5b1 f57306222def419994d2eb12d31040ad 71ee3a06d0aa476d8c8545761dde916e 94b17026e83d49d58b41fd75933166db a30c307c24524130845a7c6095e58997 0f70f2a94551429fbb025ebe54a6c58c 17337f00c7f74b3685ea2c4682e7dbee b370f7cf2d8943f593a466bad9297b8a 747d0dc389764033ad03977ab5ab66eb; do
  get "item-$item" "https://www.arcgis.com/sharing/rest/content/items/$item?f=json" && python3 - "/tmp/move/item-$item" <<'PY'
import json, sys, re
v = json.load(open(sys.argv[1]))
lic = ' '.join(re.sub('<[^>]+>', ' ', v.get('licenseInfo') or '').split())
links = re.findall(r'href=.([^\'" ]+)', v.get('licenseInfo') or '')
print('ITEM', v.get('id'), v.get('owner'), '|', v.get('title'), '|', v.get('accessInformation'))
print('   license:', lic[:1200])
print('   links:', links)
PY
done
# Caltrans' own items for its camera service.
for q in 'CCTV owner:Caltrans_GIS' 'owner:CaltransHQ CCTV' 'Caltrans CCTV'; do
  enc=$(python3 -c "import urllib.parse,sys;print(urllib.parse.quote(sys.argv[1]))" "$q")
  get agol-ct "https://www.arcgis.com/sharing/rest/search?q=$enc&num=30&f=json" && python3 - <<'PY'
import json, re
for r in json.load(open('/tmp/move/agol-ct')).get('results', []):
    lic = ' '.join(re.sub('<[^>]+>', ' ', r.get('licenseInfo') or '').split())[:200]
    print('CT|%s|%s|%s|%s|%s' % (r.get('id'), r.get('owner'), r.get('title'), r.get('url'), lic))
PY
done
echo "##### done (fail=$fail)"
exit $fail
