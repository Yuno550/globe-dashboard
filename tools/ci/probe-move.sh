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

echo "##### Trains in Finland (default on)"
if get fi "https://rata.digitraffic.fi/api/v1/train-locations/latest/" -H "$DT"; then
  python3 -c "import json;v=json.load(open('/tmp/move/fi'));print(len(v),'trains');print(json.dumps(v[:1]))" || fail=1
else
  fail=1
fi
get fi-meta "https://rata.digitraffic.fi/api/v1/live-trains?version=0" -H "$DT" \
  && python3 -c "import json;v=json.load(open('/tmp/move/fi-meta'));print(len(v),'timetabled trains')"

echo "##### Dutch buses and trains, OVapi (opt-in)"
get nl "https://gtfs.ovapi.nl/nl/vehiclePositions.pb" -H "Accept-Encoding: gzip"

echo "##### Ships off Norway, Kystverket open AIS (opt-in, raw TCP)"
if timeout 20 bash -c 'exec 3<>/dev/tcp/153.44.253.27/5631 && head -c 600 <&3' 2>&1 | head -5; then :; else
  echo "no answer from 153.44.253.27:5631 in 20 s"
fi

echo "##### Road cameras (default on): list, then one picture"
cam() { # name list-url python-expression-giving-first-picture-url
  local name=$1 url=$2 expr=$3
  if ! get "cam-$name" "$url"; then fail=1; return; fi
  local pic
  pic=$(python3 -c "import json;v=json.load(open('/tmp/move/cam-$name'));f=[x['attributes'] for x in v.get('features',[])];print(len(f),'cameras',file=__import__('sys').stderr);print(next((p for p in ($expr for a in f) if p and p.startswith('https://')),''))")
  [ -n "$pic" ] || { echo "no https picture"; fail=1; return; }
  echo "picture: $pic"
  get "pic-$name" "$pic" || fail=1
}
cam iowa "https://services.arcgis.com/8lRhdTsQyJpO52F1/arcgis/rest/services/Traffic_Cameras_View/FeatureServer/0/query?where=1%3D1&outFields=COMMON_ID,Desc_,ImageURL&outSR=4326&f=json" "a.get('ImageURL')"
cam illinois "https://services2.arcgis.com/aIrBD8yn1TDTEXoz/arcgis/rest/services/TrafficCamerasTM_Public/FeatureServer/0/query?where=1%3D1&outFields=CameraLocation,CameraDirection,SnapShot,TooOld&outSR=4326&f=json" "(None if a.get('TooOld') in (True,'true') else a.get('SnapShot'))"
cam york "https://ww8.yorkmaps.ca/arcgis/rest/services/OpenData/Traffic/MapServer/0/query?where=1%3D1&outFields=FACILITYID,photo,cameralocation&outSR=4326&f=json" "a.get('photo')"
cam surrey "https://services5.arcgis.com/YRpe0VKTJytZSSIB/arcgis/rest/services/Traffic%20Cameras/FeatureServer/0/query?where=1%3D1&outFields=CAMERAID,LOCATION,IMAGE&outSR=4326&f=json" "a.get('IMAGE')"

echo "##### Surrey: picture status for 12 cameras"
python3 -c "import json;v=json.load(open('/tmp/move/cam-surrey'));[print(x['attributes'].get('IMAGE')) for x in v['features'][:40] if (x['attributes'].get('IMAGE') or '').startswith('https://')]" | head -12 | while read -r u; do
  curl -sS -m 20 -A "$UA" -o /dev/null -w "%{http_code} %{size_download} $u\n" "$u"
done
echo "##### Candidate: Newfoundland and Labrador highway cameras"
get nl-cams "https://services8.arcgis.com/aCyQID5qQcyrJMm2/arcgis/rest/services/TI_HighwayCamera/FeatureServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json"
python3 -c "import json;v=json.load(open('/tmp/move/nl-cams'));[print(x['attributes'].get('CamType'),x['attributes'].get('url')) for x in v['features']]" | sort | uniq -c -w4
python3 -c "import json;v=json.load(open('/tmp/move/nl-cams'));[print(x['attributes'].get('url')) for x in v['features'][:48:6]]" | while read -r u; do
  curl -sS -m 20 -A "$UA" -o /dev/null -w "%{http_code} %{size_download} %{content_type} $u\n" "$u"
done
python3 -c "import json;v=json.load(open('/tmp/move/nl-cams'));print(json.dumps(v['features'][-1]))"
for u in "https://opendata.gov.nl.ca/public/opendata/page/?page-id=licence" https://www.york.ca/york-region/statistics-and-data/open-data https://www.gov.nl.ca/ti/roads/home/; do
  curl -sS -L -m 30 -A "$UA" -o /tmp/move/page -w "PAGE %{http_code} %{url_effective}\n" "$u"
  python3 - <<'PY2'
import re, html
t = open('/tmp/move/page', encoding='utf-8', errors='replace').read()
t = re.sub(r'(?s)<(script|style)[^>]*>.*?</\1>', ' ', t)
t = ' '.join(html.unescape(re.sub('<[^>]+>', ' ', t)).split())
for m in re.finditer(r'(?i)licen[cs]e|camera|attribut|commercial', t):
    print('  ...', t[max(0, m.start()-200):m.start()+300])
    break
i = t.lower().find('you are free')
if i >= 0: print('  FREE:', t[i:i+1500])
i = t.lower().find('camera')
if i >= 0: print('  CAM:', t[max(0,i-300):i+400])
PY2
done
echo "##### done (fail=$fail)"
exit $fail
