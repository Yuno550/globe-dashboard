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
show "IGN batiment one feature, all properties" "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=BDTOPO_V3:batiment&outputFormat=application/json&srsName=EPSG:4326&BBOX=2.3375,48.8500,2.3500,48.8583,urn:ogc:def:crs:OGC:1.3:CRS84&COUNT=2&SORTBY=cleabs" 0; props
show "IGN batiment page 2 sorted" "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=BDTOPO_V3:batiment&outputFormat=application/json&srsName=EPSG:4326&BBOX=2.3375,48.8500,2.3500,48.8583,urn:ogc:def:crs:OGC:1.3:CRS84&COUNT=1000&STARTINDEX=1000&SORTBY=cleabs&PROPERTYNAME=cleabs,hauteur,altitude_minimale_sol,altitude_maximale_toit,geometrie" 0; props
show "IGN batiment Martinique (overseas)" "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=BDTOPO_V3:batiment&outputFormat=application/json&srsName=EPSG:4326&BBOX=-61.08,14.60,-61.06,14.61,urn:ogc:def:crs:OGC:1.3:CRS84&COUNT=1" 0; props
show "IGN capabilities, batiment entry" "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetCapabilities" 0
python3 - "$D/a" <<'PY2'
import sys,re
t=open(sys.argv[1],encoding='utf-8',errors='replace').read()
i=t.find('BDTOPO_V3:batiment<')
print(t[i-200:i+2500])
PY2
for id in boston-buildings-with-roof-breaks boston-3d-buildings-existing; do
show "Boston CKAN $id" "https://data.boston.gov/api/3/action/package_show?id=$id" 0
python3 -c "
import json
r=json.load(open('$D/a'))['result']
print(' ', r.get('title'), '|', r.get('license_title'), '|', r.get('modified'))
print('  notes:', r.get('notes','')[:1500])
for x in r.get('resources',[]): print('  res', x.get('format'), x.get('url'))
for k,v in r.items():
  if isinstance(v,str) and ('arcgis' in v or 'hub' in v): print('  ', k, v[:300])
"
done
show "Vancouver building-footprints-2015 meta" "https://opendata.vancouver.ca/api/explore/v2.1/catalog/datasets/building-footprints-2015" 0
python3 -c "
import json
v=json.load(open('$D/a'))
print('  ', json.dumps(v.get('metas',{}).get('default',{}), ensure_ascii=False)[:2500])
for f in v.get('fields',[]): print('   field', f['name'], f['type'], (f.get('description') or '')[:200])
"
show "Vancouver 2015 sample in box" "https://opendata.vancouver.ca/api/explore/v2.1/catalog/datasets/building-footprints-2015/exports/geojson?where=in_bbox(geo_point_2d,49.280,-123.122,49.285,-123.115)&limit=2" 0; props
show "Vancouver records count downtown square" "https://opendata.vancouver.ca/api/explore/v2.1/catalog/datasets/building-footprints-2015/records?where=in_bbox(geo_point_2d,49.2750,-123.1250,49.2833,-123.1125)&limit=1" 300; echo
show "Helsinki Rakennukset_alue_rekisteritiedot sample" "https://kartta.hel.fi/ws/geoserver/avoindata/wfs?service=WFS&version=2.0.0&request=GetFeature&typeNames=avoindata:Rakennukset_alue_rekisteritiedot&count=2&outputFormat=application/json&srsName=EPSG:4326" 0; props
show "Helsinki Rakennukset_alue sample" "https://kartta.hel.fi/ws/geoserver/avoindata/wfs?service=WFS&version=2.0.0&request=GetFeature&typeNames=avoindata:Rakennukset_alue&count=2&outputFormat=application/json&srsName=EPSG:4326" 0; props
show "Socrata catalog: building datasets" "https://api.us.socrata.com/api/catalog/v1?domains=data.calgary.ca,data.edmonton.ca,data.cityofchicago.org,data.austintexas.gov,data.seattle.gov,data.winnipeg.ca,data.cityofgainesville.org,data.kcmo.org,data.montgomerycountymd.gov,data.nola.gov,opendata.maryland.gov,data.cambridgema.gov,data.somervillema.gov&q=building&only=datasets&limit=80" 0
python3 -c "
import json
try:
  v=json.load(open('$D/a'))
  for r in v.get('results',[]):
    res=r['resource']; cols=[c for c in res.get('columns_field_name',[]) if any(k in c.lower() for k in ('heig','elev','hgt','roof','stor','floor','z_'))]
    print(' ', r['metadata']['domain'], res['id'], '|', res['name'][:70], '|', cols[:8], '|', r['metadata'].get('license'))
except Exception as e: print('  not json', e, open('$D/a').read()[:300])"
show "Toronto 3D massing resources" "https://ckan0.cf.opendata.inter.prod-toronto.ca/api/3/action/package_show?id=3d-massing" 0
python3 -c "
import json
r=json.load(open('$D/a'))['result']
for x in r.get('resources',[]): print('  res', x.get('name'), x.get('format'), x.get('datastore_active'), x.get('url'))
"
exit 0
