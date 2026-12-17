#!/usr/bin/env bash
# Round 6 b7-cams: TEMPORARY discovery run 3 (Porto CCTV list, USGS Ashcam freshness).
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
d=$(mktemp -d)
curl -sS -L -m 60 -A "$UA" -o "$d/porto" -w 'porto %{http_code} %{content_type} %{size_download}\n' "https://dadosabertos.cm-porto.pt/dataset/63aeb18d-9e19-11f1-84ed-6abdb6d5cf34/resource/03690f73-9816-4425-8c5f-10f9b52cb60f/download/ext-sistema-de-gestao-de-trafego-cctv-geojson.geojson" || true
file "$d/porto"; (gzip -dc "$d/porto" 2>/dev/null || cat "$d/porto") | head -c 2500; echo
curl -sS -L -m 60 -A "$UA" -o "$d/portocsv" "https://dadosabertos.cm-porto.pt/dataset/63aeb18d-9e19-11f1-84ed-6abdb6d5cf34/resource/154aa7a1-7cbb-44b5-94de-ce990bf0f585/download/ext-sistema-de-gestao-de-trafego-cctv.csv" || true
head -c 1500 "$d/portocsv"; echo; wc -l "$d/portocsv"
curl -sS -L -m 60 -A "$UA" -o "$d/avo" "https://avo-volcview.wr.usgs.gov/ashcam-api/webcamApi/webcams" || true
python3 -I - "$d/avo" <<'PY'
import json, sys, time, collections, urllib.parse
v = json.load(open(sys.argv[1]))
now = time.time()
cams = v.get('webcams', [])
fresh = [c for c in cams if c.get('currentImageUrl') and (now - (c.get('lastImageTimestamp') or 0)) < 2*86400]
print("total", len(cams), "with current", sum(1 for c in cams if c.get('currentImageUrl')), "fresh<2d", len(fresh))
print("fresh faa", collections.Counter(c.get('faaInd') for c in fresh))
print("fresh hosts", collections.Counter(urllib.parse.urlparse(c['currentImageUrl']).netloc for c in fresh))
print("fresh ext hosts", collections.Counter(urllib.parse.urlparse(c.get('externalUrl') or '').netloc for c in fresh).most_common(20))
print("lat ranges", min((c['latitude'] for c in fresh), default=None), max((c['latitude'] for c in fresh), default=None))
for c in fresh[:5]:
    print(" ", c['webcamCode'], c['webcamName'], c['latitude'], c['longitude'], c['currentImageUrl'], c.get('externalUrl'))
print("meta", v.get('meta'))
PY
img=$(python3 -I -c "import json,sys,time;v=json.load(open(sys.argv[1]));print(next(c['currentImageUrl'] for c in v['webcams'] if c.get('currentImageUrl') and time.time()-(c.get('lastImageTimestamp') or 0)<86400))" "$d/avo")
curl -sS -I -m 30 -A "$UA" "$img" | head -12
rm -rf "$d"
exit 0
