#!/usr/bin/env bash
# Live check of the round 6 camera catalogs (b7-cams):
#   GeoNet volcano cameras, New Zealand (CC BY 3.0 NZ, on by default)
#   USGS Ashcam volcano and FAA weather cameras, Alaska and the US (opt-in)
# Fetches each list, prints how many cameras it has and what one record holds,
# then fetches one camera's still picture and checks it is a JPEG or PNG from the
# agency's own host. A server that does not answer, or answers 406/429/5xx, is
# reported as SKIP (the app shows that in Feed Health); a list with no cameras or
# a picture that is not a picture fails the step.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
d=$(mktemp -d)
fail=0

get() { # name url -> prints http code
  curl -sS -L --compressed -m 60 -A "$UA" -o "$d/$1" -w '%{http_code}' "$2" 2>"$d/$1.err" || true
}

for spec in \
  "geonet|https://images.geonet.org.nz/volcano/cameras/all.json|images.geonet.org.nz" \
  "usgs-optin|https://avo-volcview.wr.usgs.gov/ashcam-api/webcamApi/webcams|avo-volcview.wr.usgs.gov"; do
  IFS='|' read -r name url host <<<"$spec"
  code=$(get "$name" "$url")
  if [ "$code" = 000 ] || [ "$code" = 406 ] || [ "$code" = 429 ] || [ "${code:0:1}" = 5 ]; then
    sleep 10; code=$(get "$name" "$url")
  fi
  echo "=====CAT $name http=$code bytes=$(stat -c %s "$d/$name" 2>/dev/null || echo 0)"
  if [ "$code" = 000 ] || [ "$code" = 406 ] || [ "$code" = 429 ] || [ "${code:0:1}" = 5 ]; then
    echo "SKIP $name: the server did not answer ($(head -c 160 "$d/$name.err" | tr '\n' ' '))"
    continue
  fi
  res=$(python3 -I - "$d/$name" "$name" "$host" <<'PY'
import json, sys, time
path, name, host = sys.argv[1], sys.argv[2], sys.argv[3]
raw = open(path, 'rb').read()
try:
    v = json.loads(raw.decode('utf-8-sig'))
except Exception as e:
    print("0 - not-json:%s:%r" % (e.__class__.__name__, raw[:120])); sys.exit(0)
imgs = []
if name == 'geonet':
    # A list of FeatureCollections, one per volcano; a camera that looks at two
    # volcanoes is in both. Pictures are relative ("latest/<id>.jpg").
    groups = v if isinstance(v, list) else []
    feats = [f for g in groups if isinstance(g, dict) for f in g.get('features', [])]
    print("     volcanoes %d, camera records %d" % (len(groups), len(feats)), file=sys.stderr)
    for f in feats:
        rel = (f.get('properties') or {}).get('latest-image-large') or ''
        print("     %s %s %s" % (f.get('id'), (f.get('geometry') or {}).get('coordinates'), rel), file=sys.stderr)
        if rel.startswith('latest/') and rel.endswith('.jpg') and '..' not in rel:
            imgs.append('https://' + host + '/volcano/cameras/' + rel)
else:
    cams = v.get('webcams', []) if isinstance(v, dict) else []
    now = time.time()
    fresh = [c for c in cams if c.get('hasImages') == 'Y' and c.get('currentImageUrl')
             and now - (c.get('lastImageTimestamp') or 0) < 2 * 86400 and c.get('latitude') and c.get('longitude')]
    print("     all %d, with a picture from the last 2 days %d" % (len(cams), len(fresh)), file=sys.stderr)
    imgs = [c['currentImageUrl'] for c in fresh if c['currentImageUrl'].startswith('https://' + host + '/ashcam-api/images/webcams/')]
imgs = list(dict.fromkeys(imgs))
print(len(imgs), imgs[0] if imgs else '-')
PY
)
  count=${res%% *}; img=${res#* }
  echo "     cameras=$count"
  if [ "${count:-0}" -lt 1 ] 2>/dev/null || [ "$img" = "-" ]; then
    echo "FAIL $name: no cameras with a picture ($res)"; fail=1; continue
  fi
  for try in 1 2; do
    meta=$(curl -sS -L -m 40 -A "$UA" -o "$d/$name.pic" -w '%{http_code} %{size_download} %{content_type}' "$img" 2>&1) || true
    magic=$(head -c 4 "$d/$name.pic" 2>/dev/null | od -An -tx1 | tr -d ' \n')
    head=$(curl -sS -I -m 30 -A "$UA" "$img" 2>/dev/null | head -1 | tr -d '\r')
    echo "     picture $img -> $meta first=$magic (HEAD: $head)"
    # Ask again only when nothing came back (a picture caught mid-write is empty).
    [ -s "$d/$name.pic" ] && break
    sleep 5
  done
  case "$meta" in
    000*|406*|429*|5*) echo "SKIP $name: the picture host did not answer" ;;
    *) [ -s "$d/$name.pic" ] || meta="empty" ;;
  esac
  case "$meta" in
    000*|406*|429*|5*) ;;
    empty) echo "SKIP $name: the picture came back empty twice" ;;
    *) case "$magic" in
         ffd8ff*|89504e47) echo "OK $name" ;;
         *) echo "FAIL $name: picture is not a JPEG or PNG"; fail=1 ;;
       esac ;;
  esac
done
rm -rf "$d"
if [ "$fail" -ne 0 ]; then
  echo "probe-b7-cams: at least one catalog failed"; exit 1
fi
echo "probe-b7-cams: done"
