#!/usr/bin/env bash
# Round 6 (b5-cities): discovery pass. Prints what candidate official building
# sources answer right now, so their fields and licenses can be read. Never fails.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
show() {
  # $1 label, $2 url, $3 bytes to print
  echo "=== $1"
  echo "    $2"
  info=$(curl -sS -L -m 90 -A "$UA" -o "$D/a" -w "%{http_code} bytes %{size_download} type %{content_type} time %{time_total}s" "$2" 2>"$D/err")
  echo "    status $info $(head -c 200 "$D/err")"
  head -c "${3:-3000}" "$D/a"; echo
}
props() {
  python3 -c "
import json,sys
try:
  v=json.load(open('$D/a'))
except Exception as e:
  print('  not json', e); sys.exit()
fs=v.get('features') or []
print('  numberMatched', v.get('numberMatched'), 'numberReturned', v.get('numberReturned'), 'features', len(fs), 'keys', list(v.keys())[:8])
for f in fs[:2]:
  print('  id', f.get('id'), 'geom', (f.get('geometry') or {}).get('type'))
  print('  props', json.dumps(f.get('properties'), ensure_ascii=False)[:1800])
"
}
socmeta() {
  # $1 domain, $2 id
  show "Socrata meta $1 $2" "https://$1/api/views/$2.json" 0
  python3 -c "
import json
v=json.load(open('$D/a'))
print('  name:', v.get('name'), '| license:', json.dumps(v.get('license')), '| attribution:', v.get('attribution'), '| attributionLink:', v.get('attributionLink'))
print('  rows updated:', v.get('rowsUpdatedAt'), '| description:', (v.get('description') or '')[:900])
for c in v.get('columns',[]): print('   col', c.get('fieldName'), c.get('dataTypeName'), (c.get('description') or '')[:160])
"
}
socmeta data.edmonton.ca jpxi-a9a5
show "Edmonton rooflines sample" "https://data.edmonton.ca/resource/jpxi-a9a5.geojson?\$limit=2" 0; props
socmeta data.brla.gov w2dv-n5tp
show "Baton Rouge footprints sample" "https://data.brla.gov/resource/w2dv-n5tp.geojson?\$limit=2" 0; props
socmeta data.colorado.gov emiz-7jkv
show "Boulder County footprints sample" "https://data.colorado.gov/resource/emiz-7jkv.geojson?\$limit=2" 0; props
socmeta datahub.austintexas.gov 3qcc-8uhz
show "Austin 2013 footprints sample" "https://datahub.austintexas.gov/resource/3qcc-8uhz.geojson?\$limit=2" 0; props
show "Boston roofprints layers" "https://gis.bostonplans.org/hosting/rest/services/Boston_Building_Roofprints/FeatureServer/layers?f=json" 0
python3 -c "
import json
v=json.load(open('$D/a'))
for L in v.get('layers',[]):
  print('  layer', L.get('id'), L.get('name'), L.get('geometryType'), 'max', L.get('maxRecordCount'), 'formats', L.get('supportedQueryFormats'), 'hasZ', L.get('hasZ'))
  print('  copyright', L.get('copyrightText'), '| desc', (L.get('description') or '')[:600])
  for f in L.get('fields',[]): print('   field', f['name'], f['type'], f.get('alias'))
print('  raw', json.dumps(v)[:400] if not v.get('layers') else '')
"
show "Melbourne dataset metas" "https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints" 0
python3 -c "
import json; v=json.load(open('$D/a')); m=v.get('metas',{}).get('default',{})
print('  ', {k:m.get(k) for k in ('title','license','license_url','publisher','attributions','modified','records_count','data_processed')})"
exit 0
