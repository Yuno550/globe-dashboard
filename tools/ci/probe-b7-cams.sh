#!/usr/bin/env bash
# Round 6 b7-cams: TEMPORARY discovery run 2: searches official open data
# catalogues (CKAN) for camera datasets and prints title, publisher, license and
# resource links, so each can be checked before any feed is added.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
d=$(mktemp -d)
ckan() {
  name=$1; base=$2; q=$3
  code=$(curl -sS -L -m 60 -A "$UA" -o "$d/$name" -w '%{http_code}' -G "$base/api/3/action/package_search" --data-urlencode "q=$q" --data-urlencode "rows=25" 2>&1) || true
  echo "=====CKAN $name q=$q -> $code"
  python3 -I - "$d/$name" <<'PY'
import json, sys
try:
    v = json.load(open(sys.argv[1], encoding='utf-8-sig'))
except Exception as e:
    print("  not json:", e, open(sys.argv[1], 'rb').read()[:200]); sys.exit(0)
r = v.get('result') or {}
print("  count", r.get('count'))
for p in r.get('results', [])[:25]:
    org = (p.get('organization') or {}).get('title', '')
    print("  *", p.get('name'), "|", (p.get('title') or '')[:90], "|", org[:60], "|", p.get('license_title') or p.get('license_id'), "|", (p.get('metadata_modified') or '')[:10])
    for res in (p.get('resources') or [])[:6]:
        print("      -", (res.get('format') or '')[:10], (res.get('url') or '')[:200])
PY
}
ckan porto "https://opendata.porto.digital" "cctv"
ckan lisboa "https://dados.cm-lisboa.pt" "camaras"
ckan austria "https://www.data.gv.at/katalog" "webcam"
ckan austria2 "https://www.data.gv.at/katalog" "verkehrskamera"
ckan slovenia "https://podatki.gov.si" "kamere"
ckan croatia "https://data.gov.hr/ckan" "kamere"
ckan italy "https://www.dati.gov.it/opendata" "webcam"
ckan italy2 "https://www.dati.gov.it/opendata" "telecamere traffico"
ckan australia "https://data.gov.au/data" "traffic cameras"
ckan chile "https://datos.gob.cl" "camaras"
ckan mexico "https://datos.gob.mx" "camaras"
ckan japan "https://data.e-gov.go.jp/data" "道路カメラ"
ckan thailand "https://data.go.th" "CCTV"
ckan southafrica "https://data.gov.za" "camera"
ckan kenya "https://www.opendata.go.ke" "camera"
ckan czech "https://data.gov.cz" "kamery"
ckan poland "https://dane.gov.pl" "kamery"
ckan wa "https://catalogue.data.wa.gov.au" "camera"
ckan sa "https://data.sa.gov.au/data" "camera"
ckan qld "https://www.data.qld.gov.au" "traffic camera"
ckan vic "https://discover.data.vic.gov.au" "traffic camera"
ckan nz "https://catalogue.data.govt.nz" "camera"
rm -rf "$d"
exit 0
