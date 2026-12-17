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
show "Melbourne ODS dataset meta" "https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints" 4000
show "Melbourne export in_bbox(geo_point_2d,lat_s,lon_w,lat_n,lon_e)" "https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints/exports/geojson?where=in_bbox(geo_point_2d,-37.818,144.962,-37.814,144.968)&limit=3" 3000
show "Melbourne export in_bbox(geo_point_2d,lat_n,lon_w,lat_s,lon_e)" "https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints/exports/geojson?where=in_bbox(geo_point_2d,-37.814,144.962,-37.818,144.968)&limit=3" 600
show "Melbourne records count in box" "https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints/records?where=in_bbox(geo_point_2d,-37.8225,144.95,-37.8142,144.9625)&limit=1&select=structure_id" 600
show "IGN BD TOPO batiment (CRS84 bbox)" "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=BDTOPO_V3:batiment&outputFormat=application/json&srsName=EPSG:4326&BBOX=2.2930,48.8570,2.2990,48.8600,urn:ogc:def:crs:OGC:1.3:CRS84&COUNT=2" 4000
show "IGN BD TOPO batiment hits" "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=BDTOPO_V3:batiment&resultType=hits&BBOX=2.3375,48.8500,2.3500,48.8583,urn:ogc:def:crs:OGC:1.3:CRS84" 800
show "IGN capabilities (batiment entries)" "https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetCapabilities" 0
grep -o '<wfs:FeatureType><wfs:Name>BDTOPO_V3:batiment</wfs:Name>.\{0,1500\}' "$D/a" | head -c 1600; echo
grep -o 'CountDefault[^<]*<[^<]*<[^<]*' "$D/a" | head -3; grep -o 'ImplementsResultPaging[^/]*/[^/]*' "$D/a" | head -2
show "Boston buildings layer query" "https://gis.boston.gov/arcgis/rest/services/CityServices/OPEN_DATA/MapServer/1/query?where=1%3D1&geometry=-71.060,42.355,-71.056,42.358&geometryType=esriGeometryEnvelope&inSR=4326&spatialRel=esriSpatialRelIntersects&outFields=*&outSR=4326&f=geojson&resultRecordCount=2" 3000
show "Boston CKAN roof breaks" "https://data.boston.gov/api/3/action/package_show?id=boston-buildings-with-roof-breaks" 4000
show "Boston CKAN search buildings" "https://data.boston.gov/api/3/action/package_search?q=buildings&rows=20&fl=name,title,license_id" 0
python3 -c "
import json,sys
try:
  v=json.load(open('$D/a'))
  for p in v['result']['results']:
    print(' ', p.get('name'), '|', p.get('title'), '|', p.get('license_id'), '|', [r.get('url') for r in p.get('resources',[])][:4])
except Exception as e: print('  not json', e)"
show "Vancouver ODS building datasets" "https://opendata.vancouver.ca/api/explore/v2.1/catalog/datasets?where=%22building%22&limit=30&select=dataset_id" 3000
show "Socrata catalog: building footprints with heights" "https://api.us.socrata.com/api/catalog/v1?domains=data.calgary.ca,data.edmonton.ca,data.cityofchicago.org,data.austintexas.gov,data.seattle.gov,data.winnipeg.ca,data.baltimorecity.gov,data.kcmo.org&q=building&only=dataset&limit=60" 0
python3 -c "
import json
try:
  v=json.load(open('$D/a'))
  for r in v.get('results',[]):
    res=r['resource']; cols=[c for c in res.get('columns_field_name',[]) if any(k in c.lower() for k in ('heig','elev','hgt','z_','roof','storey','floor'))]
    print(' ', r['metadata']['domain'], res['id'], '|', res['name'][:70], '|', cols[:8], '|', r['metadata'].get('license'))
except Exception as e: print('  not json', e)"
show "Toronto CKAN 3D massing" "https://ckan0.cf.opendata.inter.prod-toronto.ca/api/3/action/package_show?id=3d-massing" 2500
show "Helsinki WFS capabilities (rakennus layers)" "https://kartta.hel.fi/ws/geoserver/avoindata/wfs?service=WFS&request=GetCapabilities" 0
grep -o '<Name>[^<]*[Rr]akenn[^<]*</Name>' "$D/a" | head -20
show "Brisbane ODS building datasets" "https://data.brisbane.qld.gov.au/api/explore/v2.1/catalog/datasets?where=%22building%22&limit=20&select=dataset_id" 2000
exit 0
