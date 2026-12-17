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
socmeta data.calgary.ca cchr-krqg
show "Calgary 3D buildings sample (downtown, within_box on the geometry column)" "https://data.calgary.ca/resource/cchr-krqg.geojson?\$limit=2" 0; props
socmeta data.cambridgema.gov 5zhg-nwb3
show "Cambridge buildings sample" "https://data.cambridgema.gov/resource/5zhg-nwb3.geojson?\$limit=2" 0; props
show "Boston roofprints FeatureServer" "https://gis.bostonplans.org/hosting/rest/services/Boston_Building_Roofprints/FeatureServer?f=json" 2500; echo
show "Boston roofprints layer 0" "https://gis.bostonplans.org/hosting/rest/services/Boston_Building_Roofprints/FeatureServer/0?f=json" 0
python3 -c "
import json
v=json.load(open('$D/a'))
print('  name', v.get('name'), '| type', v.get('geometryType'), '| maxRecordCount', v.get('maxRecordCount'), '| formats', v.get('supportedQueryFormats'), '| pagination', (v.get('advancedQueryCapabilities') or {}).get('supportsPagination'))
print('  copyright', v.get('copyrightText'))
print('  description', (v.get('description') or '')[:1200])
for f in v.get('fields',[]): print('   field', f['name'], f['type'], f.get('alias'))
"
show "Boston roofprints query in a box" "https://gis.bostonplans.org/hosting/rest/services/Boston_Building_Roofprints/FeatureServer/0/query?where=1%3D1&geometry=-71.060,42.355,-71.056,42.358&geometryType=esriGeometryEnvelope&inSR=4326&spatialRel=esriSpatialRelIntersects&outFields=*&outSR=4326&f=geojson&resultRecordCount=2" 0; props
show "Melbourne export, chosen fields" "https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints/exports/geojson?select=objectid,structure_id,footprint_type,footprint_max_elevation,structure_min_elevation,footprint_min_elevation,geo_shape&where=in_bbox(geo_point_2d,-37.818,144.962,-37.814,144.968)" 0; props
show "Melbourne licence meta" "https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints?select=metas" 0
python3 -c "
import json; v=json.load(open('$D/a')); m=v.get('metas',{}).get('default',{})
print('  ', {k:m.get(k) for k in ('title','license','license_url','publisher','attributions','modified','records_count')})"
for q in "building%20height" "building%20footprints" "3d%20buildings" "roofprints"; do
show "Socrata catalog everywhere: $q" "https://api.us.socrata.com/api/catalog/v1?q=$q&only=datasets&limit=100" 0
python3 -c "
import json
try:
  v=json.load(open('$D/a'))
  for r in v.get('results',[]):
    res=r['resource']; cols=[c for c in res.get('columns_field_name',[]) if any(k in c.lower() for k in ('heig','hgt','elev','roof_','top_'))]
    if cols and 'permit' not in res['name'].lower(): print(' ', r['metadata']['domain'], res['id'], '|', res['name'][:60], '|', cols[:6], '|', r['metadata'].get('license'))
except Exception as e: print('  not json', e)"
done
exit 0
