#!/usr/bin/env bash
# Discovery pass 2 (round 7, b11-cities).
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
show() { # label url bytes
  info=$(curl -sSL -m 30 -A "$UA" -o "$D/a" -w 'status %{http_code} bytes %{size_download} type %{content_type} time %{time_total}s ip %{remote_ip}' "$2" 2>&1)
  echo "$1: $(printf '%s' "$info" | tr '\n' ' ')"
  [ -s "$D/a" ] && { echo "  --- first $3 bytes:"; head -c "$3" "$D/a"; echo; }
  rm -f "$D/a"
}
for h in www.ogd.stadt-zuerich.ch ogd.stadt-zuerich.ch data.stadt-zuerich.ch www.stadt-zuerich.ch maps.zh.ch www.gis.stadt-zuerich.ch data.geo.admin.ch api3.geo.admin.ch; do
  getent ahosts $h | head -2
  show "host $h" "https://$h/" 200
done
show "Zurich WFS caps" "https://www.ogd.stadt-zuerich.ch/wfs/geoportal/Bauten___Blockmodell?SERVICE=WFS&REQUEST=GetCapabilities&VERSION=1.1.0" 5000
show "Zurich CKAN" "https://data.stadt-zuerich.ch/api/3/action/package_show?id=geo_bauten___blockmodell" 6000
VIE="https://data.wien.gv.at/daten/geo"
B="48.204000,16.363000,48.212500,16.377500,urn:ogc:def:crs:EPSG::4326"
for start in 0 2000 3900; do
  curl -sSL -m 60 -A "$UA" -o "$D/v" "$VIE?service=WFS&version=2.0.0&request=GetFeature&typeNames=ogdwien:FMZKBKMOGD&outputFormat=json&srsName=EPSG:4326&bbox=$B&sortBy=SE_SDO_ROWID&count=2000&startIndex=$start" -w "Vienna page $start: %{http_code} %{size_download} bytes %{time_total}s\n"
  python3 - "$D/v" <<'PY'
import json,sys,collections
try: v=json.load(open(sys.argv[1]))
except Exception as e: print('  not json', e, open(sys.argv[1],'rb').read(400)); sys.exit()
f=v.get('features',[])
print('  matched', v.get('numberMatched'), 'returned', v.get('numberReturned'), 'first ids', [x.get('id') for x in f[:2]], 'last', [x.get('id') for x in f[-1:]])
print('  F_KLASSE', dict(collections.Counter((x['properties'].get('F_KLASSE'), x['properties'].get('LAYER')) for x in f)))
print('  geometry', dict(collections.Counter(x['geometry']['type'] for x in f if x.get('geometry'))))
hs=sorted((x['properties'].get('O_KOTE') or 0)-(x['properties'].get('T_KOTE') or 0) for x in f if x['properties'].get('F_KLASSE')==11)
if hs: print('  heights F11: max', hs[-1], 'median', hs[len(hs)//2], 'min', hs[0])
for k in (12,13,14,16,19):
    g=[x for x in f if x['properties'].get('F_KLASSE')==k]
    if g: print('  sample', k, json.dumps(g[0]['properties']))
nt=[x for x in f if x['properties'].get('F_KLASSE')==11 and x['properties'].get('T_KOTE') is None]
print('  F11 without T_KOTE:', len(nt), 'without O_KOTE:', sum(1 for x in f if x['properties'].get('F_KLASSE')==11 and x['properties'].get('O_KOTE') is None))
tall=sorted(f, key=lambda x:-((x['properties'].get('O_KOTE') or 0)-(x['properties'].get('T_KOTE') or 0)))[:3]
for x in tall: print('  tall', json.dumps(x['properties']))
PY
done
curl -sSL -m 60 -A "$UA" "$VIE?service=WFS&version=2.0.0&request=GetFeature&typeNames=ogdwien:FMZKBKMOGD&outputFormat=json&srsName=EPSG:4326&bbox=48.20,16.60,48.205,16.61,urn:ogc:def:crs:EPSG::4326&count=10" | head -c 400; echo
curl -sSL -m 60 -A "$UA" "$VIE?service=WFS&version=2.0.0&request=GetFeature&typeNames=ogdwien:FMZKBKMOGD&outputFormat=json&srsName=EPSG:4326&bbox=48.20,16.36,48.205,16.37,urn:ogc:def:crs:EPSG::4326&count=20000" -o "$D/big" -w "count 20000: %{http_code} %{size_download}\n"; python3 -c "import json;v=json.load(open('$D/big'));print('returned', v.get('numberReturned'), 'matched', v.get('numberMatched'))"
exit 0
