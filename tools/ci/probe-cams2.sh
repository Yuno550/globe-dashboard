#!/usr/bin/env bash
# Live check of the round 1 camera catalogs (Luxembourg, Geneva, Lyon, Nebraska):
# fetches each list, prints how many cameras it has, then fetches one camera's
# still picture and checks that it is a JPEG or PNG from the agency's own host.
# Exits non-zero if any catalog sends no cameras or sends something that isn't a
# picture. A server that does not answer (twice), or answers 406/429/5xx twice, is
# reported as SKIP, and so is a picture that comes back empty twice (Geneva rewrites
# all its pictures in place each minute, so a read can land mid-write); the run fails
# only if most servers are out at once, which says the runner's own network is down.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
dir=$(mktemp -d)
fail=0
skipped=0

# name | list url | kind (kml, esri, geojson) | field holding the picture (or a template)
while IFS='|' read -r name url kind field; do
  [ -z "$name" ] && continue
  out="$dir/$name.list"
  code=$(curl -sS -L -m 60 -A "$UA" -o "$out" -w '%{http_code}' "$url" 2>&1) || true
  out_now() { # the last answer was none, or a refusal that passes (406, 429, 5xx)
    local c="${code: -3}"
    { [ ! -s "$out" ] && [ "$c" = 000 ]; } || [ "$c" = 406 ] || [ "$c" = 429 ] || [ "${c:0:1}" = 5 ]
  }
  if out_now; then
    # No answer, or a refusal that passes (Geneva's map server once answered 406
    # to every Accept header and was fine minutes later): try once more.
    sleep 15
    code=$(curl -sS -L -m 90 -A "$UA" -o "$out" -w '%{http_code}' "$url" 2>&1) || true
  fi
  if out_now; then
    # The agency's server was out from here twice. That says nothing about its
    # list, so it is reported, not failed; the app shows it in Feed Health.
    echo "=====CAT $name http=${code: -3}"
    echo "SKIP $name: the server was out twice ($(echo "$code" | head -c 120 | tr '\n' ' '))"
    skipped=$((skipped+1))
    continue
  fi
  res=$(python3 -I - "$out" "$kind" "$field" <<'PY'
import json, re, sys
path, kind, field = sys.argv[1], sys.argv[2], sys.argv[3]
raw = open(path, 'rb').read().decode('utf-8', 'replace')
imgs = []
try:
    if kind == 'kml':
        raw = re.sub(r'<!--.*?-->', '', raw, flags=re.S)
        ids = re.findall(r'<Placemark id="camera_(\d+)"', raw)
        imgs = [field.replace('{N}', n) for n in ids]
    elif kind == 'esri':
        v = json.loads(raw)
        feats = v.get('features', [])
        if field.startswith('PhotoURL'):
            feats = [f for f in feats if f.get('attributes', {}).get('Status') == 'In Service']
        imgs = [f['attributes'].get(field.split(':')[0]) for f in feats]
    else:
        v = json.loads(raw)
        imgs = [f.get('properties', {}).get(field) for f in v.get('features', [])]
except Exception as e:
    print(f"0 - could-not-read:{e.__class__.__name__}")
    sys.exit(0)
imgs = [i for i in imgs if isinstance(i, str) and i.startswith('https://')]
imgs = list(dict.fromkeys(imgs))  # one per picture, as the app counts them
print(len(imgs), imgs[0] if imgs else '-')
PY
)
  count=${res%% *}
  img=${res#* }
  echo "=====CAT $name http=$code cameras=$count"
  if [ "${count:-0}" -lt 1 ] 2>/dev/null || [ "$img" = "-" ]; then
    echo "FAIL $name: no cameras ($res)"
    fail=1
    continue
  fi
  pic="$dir/$name.pic"
  for try in 1 2; do
    meta=$(curl -sS -L -m 40 -A "$UA" -o "$pic" -w '%{http_code} %{size_download} %{content_type}' "$img" 2>&1) || true
    magic=$(head -c 4 "$pic" 2>/dev/null | od -An -tx1 | tr -d ' \n')
    echo "     picture $img -> $meta first=$magic"
    case "$magic" in ffd8ff*|89504e47) break ;; esac
    [ -s "$pic" ] && break # something that isn't a picture: no point asking again
    sleep 5
  done
  case "$magic" in
    ffd8ff*|89504e47) echo "OK $name" ;;
    *) if [ ! -s "$pic" ]; then
         # Empty twice, or no answer: the agency's camera host is out or mid-write.
         echo "SKIP $name: the picture came back empty twice ($meta)"
         skipped=$((skipped+1))
       else
         echo "FAIL $name: picture is not a JPEG or PNG"; fail=1
       fi ;;
  esac
done <<'LIST'
luxembourg|https://www.cita.lu/kml/cameras.kml|kml|https://www.cita.lu/info_trafic/cameras/images/cccam_{N}.jpg
geneva|https://ge.ch/terags/rest/services/SITG/INFOMOB_CAMERA_TEMPS_REEL/MapServer/0/query?where=1%3D1&outFields=NOM,DIRECTION,LABEL1,IMAGE&outSR=4326&f=json|esri|IMAGE
lyon|https://data.grandlyon.com/geoserver/metropole-de-lyon/ows?SERVICE=WFS&VERSION=2.0.0&request=GetFeature&typename=metropole-de-lyon:pvo_patrimoine_voirie.pvocameracriter&outputFormat=application/json&SRSNAME=EPSG:4326|geojson|url
nebraska-optin|https://giscat.ne.gov/dot/rest/services/HighwayCamerasDOT/MapServer/0/query?where=1%3D1&outFields=IRISID,PhotoURL,Status,location&outSR=4326&f=json|esri|PhotoURL
LIST

rm -rf "$dir"
if [ "$skipped" -ge 3 ]; then
  echo "probe-cams2: $skipped of 4 servers were out at once: treating that as a network problem here"
  fail=1
fi
if [ "$fail" -ne 0 ]; then
  echo "probe-cams2: at least one catalog failed"
  exit 1
fi
if [ "$skipped" -gt 0 ]; then
  echo "probe-cams2: $((4 - skipped)) of 4 catalogs answered with cameras and a picture; $skipped skipped (server out from here, see SKIP above)"
else
  echo "probe-cams2: all 4 catalogs answered with cameras and a picture"
fi
