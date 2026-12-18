#!/usr/bin/env bash
# Live check for the "move" sources (ships off Norway, trains in Finland and
# the Netherlands) and the extra road camera catalogs. Prints what each
# official address sends now; exits non-zero only when a source the app
# turns on by default sends nothing usable. A server that is out (no answer,
# 429 or 5xx) is a SKIP for that source; see outside.sh for the rule.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
DT="Digitraffic-User: northern-lights/0.3"
fail=0
mkdir -p /tmp/move

get() { # name url [extra curl args...]
  local name=$1 url=$2; shift 2
  local out="/tmp/move/$name"
  local code
  code=$(curl -sS -L --compressed -m 60 -A "$UA" "$@" -o "$out" -w '%{http_code} %{size_download} %{content_type}' "$url" 2>&1)
  echo "=====$name $code"
  LAST="$code"
  [ "$(out_code "$code")" = 200 ] || return 1
  return 0
}

echo "##### Trains in Finland (default on)"
out_checked
if get fi "https://rata.digitraffic.fi/api/v1/train-locations/latest/" -H "$DT"; then
  python3 -c "import json;v=json.load(open('/tmp/move/fi'));print(len(v),'trains');print(json.dumps(v[:1]))" || fail=1
elif out_now "$LAST"; then
  out_skip fi "$LAST"
else
  fail=1
fi
get fi-meta "https://rata.digitraffic.fi/api/v1/live-trains?version=0" -H "$DT" \
  && python3 -c "import json;v=json.load(open('/tmp/move/fi-meta'));print(len(v),'timetabled trains')"

echo "##### Dutch buses and trains, OVapi (opt-in)"
get nl "https://gtfs.ovapi.nl/nl/vehiclePositions.pb" -H "Accept-Encoding: gzip"

echo "##### Ships off Norway, Kystverket open AIS (opt-in, raw TCP)"
ais=$(timeout 20 bash -c 'exec 3<>/dev/tcp/153.44.253.27/5631 && head -c 600 <&3' 2>&1)
if [ -n "$ais" ]; then echo "$ais" | head -5; else echo "no answer from 153.44.253.27:5631 in 20 s"; fi

echo "##### Road cameras (default on): list, then one picture"
cam() { # name list-url picture-prefix python-expression-giving-the-picture-url-of-record-a
  local name=$1 url=$2 prefix=$3 expr=$4 pic ok=0 out=0 tried=0
  out_checked
  if ! get "cam-$name" "$url"; then
    if out_now "$LAST"; then out_skip "$name" "$LAST"; else echo "FAIL $name: the camera list answered $(out_code "$LAST")"; fail=1; fi
    return
  fi
  python3 - "/tmp/move/cam-$name" "$prefix" "$expr" > "/tmp/move/pics-$name" <<'PY2' || { echo "FAIL $name: the camera list could not be read"; fail=1; return; }
import json, sys
v = json.load(open(sys.argv[1]))
recs = [x.get('attributes', {}) for x in v.get('features', [])]
print(len(recs), 'cameras', file=sys.stderr)
pics = [eval(sys.argv[3], {}, {'a': a}) for a in recs]
for p in [p for p in pics if p and p.startswith(sys.argv[2])][:5]:
    print(p)
PY2
  [ -s "/tmp/move/pics-$name" ] || { echo "FAIL $name: no picture on the agency's own host"; fail=1; return; }
  while read -r pic; do
    echo "picture: $pic"
    tried=$((tried + 1))
    if ! get "pic-$name" "$pic"; then
      out_now "$LAST" && out=$((out + 1))
      # Two pictures in a row out (each can take a minute to time out) is enough to tell.
      [ "$out" -ge 2 ] && [ "$out" = "$tried" ] && break
      continue
    fi
    if [ "$(head -c 3 "/tmp/move/pic-$name" | od -An -tx1 | tr -d ' \n')" = "ffd8ff" ]; then ok=1; break; fi
  done < "/tmp/move/pics-$name"
  if [ $ok = 1 ]; then
    echo "OK $name"
  elif [ "$out" -gt 0 ] && [ "$out" = "$tried" ]; then
    # Every picture timed out or answered 429/5xx: the agency's picture host is out now.
    out_skip "$name" "the picture host: $LAST"
  else
    echo "FAIL $name: none of the first five pictures answered with a JPEG"; fail=1
  fi
}
cam iowa "https://services.arcgis.com/8lRhdTsQyJpO52F1/arcgis/rest/services/Traffic_Cameras_View/FeatureServer/0/query?where=1%3D1&outFields=COMMON_ID,Desc_,ImageURL&outSR=4326&f=json" "https://atmsqf.iowadot.gov/" "a.get('ImageURL')"
cam illinois "https://services2.arcgis.com/aIrBD8yn1TDTEXoz/arcgis/rest/services/TrafficCamerasTM_Public/FeatureServer/0/query?where=1%3D1&outFields=CameraLocation,CameraDirection,SnapShot,TooOld&outSR=4326&f=json" "https://cctv.travelmidwest.com/" "(None if a.get('TooOld') in (True,'true') else a.get('SnapShot'))"
cam york "https://ww8.yorkmaps.ca/arcgis/rest/services/OpenData/Traffic/MapServer/0/query?where=1%3D1&outFields=FACILITYID,photo,cameralocation&outSR=4326&f=json" "https://ww5.yorkmaps.ca/" "a.get('photo')"
cam surrey "https://services5.arcgis.com/YRpe0VKTJytZSSIB/arcgis/rest/services/Traffic%20Cameras/FeatureServer/0/query?where=1%3D1&outFields=CAMERAID,LOCATION,IMAGE&outSR=4326&f=json" "https://stcameleonprod.blob.core.windows.net/prodcameleon-blob/" "a.get('IMAGE')"
cam newfoundland "https://services8.arcgis.com/aCyQID5qQcyrJMm2/arcgis/rest/services/TI_HighwayCamera/FeatureServer/0/query?where=1%3D1&outFields=location,url&outSR=4326&f=json" "https://www.gov.nl.ca/ti/highway-cams/" "a.get('url')"

out_verdict probe-move || fail=1
echo "##### done (fail=$fail)"
exit $fail
