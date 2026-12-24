#!/usr/bin/env bash
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
g() { # label, curl args
  local l=$1; shift
  echo "== $l"
  curl -sS -m 60 -o $D/o -D $D/h -w '   %{http_code} %{size_download} %{content_type} http%{http_version} %{time_total}s\n' "$@" 2>&1
}
body() { head -c ${1:-700} $D/o | tr '\n' ' '; echo; }
N=https://ogc-api.nrw.de/3dg/v1
g landing -A "$UA" "$N?f=json"; body 1500; cat $D/h
g collection -A "$UA" "$N/collections/building?f=json"; body 6000
g "api doc" -A "$UA" "$N/api?f=json"
python3 - $D/o <<'P'
import json,sys
try:
  d=json.load(open(sys.argv[1])); print(d.get('info')); p=d['paths']; print(list(p))
  for k in p:
    if k.endswith('/items'): print(json.dumps(p[k]['get'].get('parameters'))[:3000])
  print(json.dumps({k:v for k,v in d.get('components',{}).get('parameters',{}).items() if 'bbox' in k or 'imit' in k or k in('f','offset')})[:3000])
except Exception as e: print('no api',e)
P
I=$N/collections/building/items
g "items bare" -A "$UA" "$I"; body
g "items limit1 cityjson" -A "$UA" "$I?f=cityjson&limit=1"; body
g "items limit1 json" -A "$UA" "$I?f=json&limit=1"; body
g "items limit1 html" -A "$UA" "$I?f=html&limit=1"; body 200
g "items cityjsonseq" -A "$UA" "$I?f=cityjsonseq&limit=1"; body
g "items citygml" -A "$UA" "$I?f=citygml&limit=1"; body
g "items bbox only" -A "$UA" "$I?bbox=6.95,50.935,6.9625,50.94333&limit=1"; body
g "items bbox, encoded commas" -A "$UA" "$I?f=cityjson&bbox=6.95%2C50.935%2C6.9625%2C50.94333&limit=1"; body
g "items bbox, Accept only" -A "$UA" -H 'Accept: application/city+json' "$I?bbox=6.95,50.935,6.9625,50.94333&limit=1"; body
g "items bbox, plain curl" "$I?f=cityjson&bbox=6.95,50.935,6.9625,50.94333&limit=1"; body
g "items bbox, http1.1" --http1.1 -A "$UA" "$I?f=cityjson&bbox=6.95,50.935,6.9625,50.94333&limit=1"; body
g "queryables" -A "$UA" "$N/collections/building/queryables?f=json"; body 2000
g "host root" -A "$UA" "https://ogc-api.nrw.de/"; body 500
for x in lika/v1 gebref/v1 dvg/v1 inspire-us-feuerwehr/v1; do g "other api $x" -A "$UA" "https://ogc-api.nrw.de/$x?f=json"; body 300; done
g "other api items lika" -A "$UA" "https://ogc-api.nrw.de/lika/v1/collections/gebaeude_bauwerk/items?f=json&limit=1"; body 300
B=https://www.opengeodata.nrw.de/produkte/geobasis/3dg
g "open data 3dg index" -A "$UA" "$B/index.json"; body 1500
g "open data 3dg dir" -A "$UA" "$B/"; body 1500
g "lod2_gml index" -A "$UA" "$B/lod2_gml/index.json"; body 2500
g "lod2_gml dir" -A "$UA" "$B/lod2_gml/lod2_gml/index.json"; body 1500
python3 - $D/o <<'P'
import json,sys
try:
  d=json.load(open(sys.argv[1])); s=json.dumps(d); import re
  f=re.findall(r'LoD2_[^"]+',s); print(len(f), [x for x in f if '_356_56' in x][:12])
except Exception as e: print(e)
P
g "tile 356_5645 HEAD-ish" -A "$UA" "$B/lod2_gml/lod2_gml/LoD2_32_356_5645_1_NW.gml"; cat $D/h; body 3500; grep -c '<bldg:Building ' $D/o; grep -o 'creationDate>[^<]*' $D/o | sort | uniq -c | sort -rn | head -5
echo "######## SF"
g "SF columns" -A "$UA" "https://data.sf.gov/api/views/ynuv-fyni.json"
python3 - $D/o <<'P'
import json,sys
d=json.load(open(sys.argv[1]))
print((d.get('description') or '')[:3000])
for c in d['columns']: print(c['fieldName'],'|',c['dataTypeName'],'|',(c.get('description') or '')[:400])
print(json.dumps(d.get('metadata',{}).get('attachments')))
P
g "SF rows" -A "$UA" 'https://data.sf.gov/resource/ynuv-fyni.json?$where=within_box(shape,37.802,-122.4145,37.780,-122.388)&$select=*&$limit=9000'
python3 - $D/o <<'P'
import json,sys
r=json.load(open(sys.argv[1]))
def n(x,k):
  try: return float(x.get(k))
  except: return None
ks=[k for k in r[0] if k!='shape']; print(len(r), ks)
def show(x): print({k:x.get(k) for k in ks if k.startswith(('sf16','hgt','gnd','p2010','globalid_no'))}, x['shape']['coordinates'][0][0][0])
key='hgt_maxcm' if 'hgt_maxcm' in ks else [k for k in ks if 'hgt' in k and 'max' in k][0]
print('key',key)
for x in r:
  if x.get('sf16_bldgid')=='201006.0000687': show(x)
for x in sorted(r,key=lambda x:-(n(x,key) or 0))[:45]: show(x)
P
cp $D/o $D/sf.json
echo "######## Zurich"
for u in "https://www.ogd.stadt-zuerich.ch/wfs/geoportal/Bauten___Blockmodell?SERVICE=WFS&REQUEST=GetCapabilities&VERSION=1.1.0" "https://www.stadt-zuerich.ch/geodaten/download/Bauten___Blockmodell?format=10009" "https://data.stadt-zuerich.ch/api/3/action/package_show?id=geo_bauten___blockmodell"; do g "$u" -L -A "$UA" "$u"; body 600; done
python3 - $D/o <<'P'
import json,sys
try:
  d=json.load(open(sys.argv[1]))['result']; print(d.get('license_id'),d.get('license_title'))
  for r in d['resources']: print(r.get('format'),r.get('url'))
except Exception as e: print(e)
P
