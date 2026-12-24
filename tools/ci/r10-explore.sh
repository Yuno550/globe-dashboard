#!/usr/bin/env bash
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
I=https://ogc-api.nrw.de/3dg/v1/collections/building/items
echo "== API doc: f and limit"
curl -sS -m 60 -A "$UA" "https://ogc-api.nrw.de/3dg/v1/api?f=json" -o $D/api
python3 - $D/api <<'P'
import json,sys
p=json.load(open(sys.argv[1]))['components']['parameters']
for k in ('fFeatures','limitFeatures_building','offsetFeatures','crsFeatures_building','clampToEllipsoid','profileFeatures_building'): print(json.dumps(p.get(k))[:1500])
P
echo "== one building, whole"
curl -sS -m 60 -A "$UA" "$I?f=citygml&limit=1&bbox=6.950000,50.933333,6.962500,50.941667" | head -c 9000; echo
B="$I?f=citygml&bbox=6.950000,50.933333,6.962500,50.941667"
for q in "limit=250&offset=0" "limit=1000&offset=0" "limit=1000&offset=1000" "limit=1000&offset=2000" "limit=250&offset=500000" "limit=2&offset=0"; do
  curl -sS -m 180 -A "$UA" --compressed -o $D/o -D $D/h -w "$q: %{http_code} %{size_download} %{content_type} %{time_total}s\n" "$B&$q"
  python3 - $D/o <<'P'
import re,sys
t=open(sys.argv[1],'rb').read().decode('utf8','replace')
print('  chars',len(t),'members',t.count('<core:cityObjectMember'),'Building',len(re.findall('<bldg:Building[ >]',t)),'parts',len(re.findall('<bldg:BuildingPart[ >]',t)),'lod1',t.count('<bldg:lod1Solid'),'lod2ms',t.count('<bldg:lod2MultiSurface'),'lod2solid',t.count('<bldg:lod2Solid'),'pos',t.count('<gml:pos>'),'posList',t.count('<gml:posList'),'srs',set(re.findall('srsName="[^"]*"',t)),'number',re.findall('number[A-Z][a-z]+="[^"]*"',t[:3000]),'ends',repr(t[-60:]))
P
  grep -i 'rel="next"\|number\|content-crs' $D/h | cut -c1-300
done
curl -sS -m 60 -A "$UA" -o /dev/null -w 'crs 25832: %{http_code} %{size_download}\n' "$B&limit=1&crs=http://www.opengis.net/def/crs/EPSG/0/25832"
echo "######## SF"
curl -sS -m 120 -A "$UA" -o $D/sf 'https://data.sf.gov/resource/ynuv-fyni.json?$select=sf16_bldgid,p2010_name,p2010_zminn88ft,p2010_zmaxn88ft,hgt_cells50cm,hgt_maxcm,hgt_meancm,hgt_stdcm,hgt_majoritycm,hgt_median_m,gnd_min_m&$where=hgt_median_m%3E50&$limit=5000'
curl -sS -m 120 -A "$UA" -o $D/all 'https://data.sf.gov/resource/ynuv-fyni.json?$select=sf16_bldgid,p2010_zminn88ft,p2010_zmaxn88ft,hgt_maxcm,hgt_meancm,hgt_stdcm,hgt_median_m&$limit=200000'
python3 - $D/sf $D/all <<'P'
import json,sys
r=json.load(open(sys.argv[1])); a=json.load(open(sys.argv[2]))
f=lambda x,k: float(x.get(k) or 0)
def v(x): return f(x,'hgt_median_m'),f(x,'hgt_maxcm')/100,(f(x,'p2010_zmaxn88ft')-f(x,'p2010_zminn88ft'))*.3048
print(len(r) if isinstance(r,list) else r, len(a))
hi=[x for x in a if f(x,'hgt_median_m')>=50]
ok=[x for x in hi if abs(v(x)[1]-v(x)[2])<=.1*v(x)[1]]
print('median>=50:',len(hi),'tops agree 10%:',len(ok),'no 2010 mass:',sum(v(x)[2]<=0 for x in hi))
for lo,up in ((0,10),(10,20),(20,35),(35,50),(50,75),(75,400)):
  s=[x for x in a if lo<=v(x)[0]<up]; c=[v(x)[1]-v(x)[0] for x in s]; c.sort()
  g=[x for x in s if v(x)[1]>0 and abs(v(x)[1]-v(x)[2])<=.1*v(x)[1]]
  if s: print(lo,up,len(s),'agree',len(g),'max-median quartiles',[round(c[int(len(c)*q)],1) for q in (.25,.5,.75,.95)])
print('id median mean+std max p2010 (tall by median)')
for x in sorted(hi,key=lambda x:-v(x)[1])[:220]: print(x['sf16_bldgid'],*[round(z,1) for z in (v(x)[0],(f(x,'hgt_meancm')+f(x,'hgt_stdcm'))/100,*v(x)[1:])],'*' if x in ok else '')
P
echo "######## Zurich"
for u in "https://www.ogd.stadt-zuerich.ch/wfs/geoportal/Bauten___Blockmodell?SERVICE=WFS&REQUEST=GetCapabilities&VERSION=1.1.0" "https://www.gis.stadt-zuerich.ch/" "https://www.stadt-zuerich.ch/"; do curl -sS -m 30 -o /dev/null -A "$UA" -w "%{http_code} %{remote_ip} connect %{time_connect} $u\n" "$u"; done
curl -sSv -m 20 -o /dev/null https://www.ogd.stadt-zuerich.ch/ 2>&1 | head -8
curl -sS -m 30 -A "$UA" "https://data.stadt-zuerich.ch/api/3/action/package_show?id=geo_bauten___blockmodell" | python3 -c "
import json,sys
d=json.load(sys.stdin)['result'];print(d.get('license_id'),d.get('license_title'))
for r in d['resources']: print(r.get('format'),r.get('url'))"
