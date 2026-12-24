#!/usr/bin/env bash
# Prints what the PLATEAU data catalog and one building file look like right now,
# to check the open city model reader against the real data.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
API="https://api.plateauview.mlit.go.jp/datacatalog/citygml"
mkdir -p /tmp/city
for pt in "139.7016,35.6580" "135.4959,34.7025" "139.6380,35.4437"; do
  echo "=====CATALOG $pt"
  curl -sS -m 60 -A "$UA" -o /tmp/city/cat.json -w '%{http_code} %{size_download}\n' "$API/r:$pt?types=bldg"
  python3 - <<'PY'
import json
d = json.load(open('/tmp/city/cat.json'))
print(json.dumps(d, ensure_ascii=False)[:600])
items = d.get('cities', []) if isinstance(d, dict) else d
for c in items[:3]:
    print({k: c.get(k) for k in ('cityCode', 'cityName', 'year', 'spec')})
    for f in (c.get('files') or {}).get('bldg', [])[:4]:
        print('  ', {k: f.get(k) for k in ('code', 'maxLod', 'fileSize', 'lod1', 'lod2', 'url')})
PY
done
echo "=====MESH QUERY"
curl -sS -m 60 -A "$UA" -o /tmp/city/cat.json "$API/m:53393586?types=bldg"; head -c 1500 /tmp/city/cat.json; echo
echo "=====RECT QUERY"
curl -sS -m 60 -A "$UA" "$API/r:139.69,35.65,139.71,35.67?types=bldg" | python3 -c "import json,sys;d=json.load(sys.stdin);print([(c['cityCode'],c['year'],[f['code'] for f in c.get('files',{}).get('bldg',[])]) for c in d.get('cities',[])])"
URL=$(python3 -c "import json;d=json.load(open('/tmp/city/cat.json'));print(d['cities'][0]['files']['bldg'][0]['url'])")
echo "=====FILE $URL"
start=$(date +%s)
curl -sS -m 300 -A "$UA" -H 'Accept-Encoding: gzip' -D /tmp/city/h.txt -o /tmp/city/b.gml --compressed "$URL" -w 'status %{http_code} bytes %{size_download} type %{content_type}\n'
echo "took $(( $(date +%s) - start ))s"; grep -i 'content-encoding\|content-length\|cache-control\|access-control' /tmp/city/h.txt
python3 - <<'PY'
import re
b = open('/tmp/city/b.gml', 'rb').read()
t = b.decode('utf-8', 'replace')
print('size', len(b))
print(t[:2500])
for tag in ['<bldg:Building ', '<bldg:Building>', '<bldg:BuildingPart', '<bldg:lod0RoofEdge', '<bldg:lod0FootPrint', '<bldg:lod1Solid', '<bldg:lod2Solid', '<bldg:lod2MultiSurface', '<bldg:RoofSurface', '<bldg:WallSurface', '<bldg:GroundSurface', '<bldg:OuterCeilingSurface', '<bldg:ClosureSurface', '<gml:posList', '<gml:interior', '<gml:exterior', 'srsDimension', '<app:appearanceMember', '<app:ParameterizedTexture', '<bldg:measuredHeight', 'xlink:href', '<gml:CompositeSurface', '<gml:Polygon', '<gml:Triangle', '<bldg:opening', '<bldg:Window', '<bldg:Door', 'lod3', '<core:cityObjectMember']:
    print(f'{tag:28s} {t.count(tag)}')
i = t.find('<bldg:lod2MultiSurface')
j = t.rfind('<bldg:Building', 0, i)
print('=====ONE LOD2 BUILDING')
blk = t[j:t.find('</bldg:Building>', j) + 16]
blk = re.sub(r'(<gml:posList[^>]*>)([^<]{0,160})[^<]*', r'\1\2 ...', blk)
print(blk[:9000])
i = t.find('<bldg:lod1Solid')
j = t.rfind('<bldg:Building', 0, i)
print('=====ONE LOD1 BUILDING')
blk = t[j:t.find('</bldg:Building>', j) + 16]
blk = re.sub(r'(<gml:posList[^>]*>)([^<]{0,160})[^<]*', r'\1\2 ...', blk)
print(blk[:5000])
PY
gzip -c /tmp/city/b.gml | wc -c
echo "=====3DBAG (one page in Amsterdam)"
curl -sSL -m 90 -A "$UA" -o /tmp/city/bag.json -w 'status %{http_code} bytes %{size_download} type %{content_type} from %{url_effective}\n' \
  "https://api.3dbag.nl/collections/pand/items?bbox=121000,487000,121200,487200&limit=10"
python3 -c "import json;d=json.load(open('/tmp/city/bag.json'));print(d.get('type'),len(d.get('features',[])),'features',(d.get('metadata') or {}).get('transform'),[l.get('rel') for l in d.get('links',[])])" || true
# The license the collection itself links, asked at the same address the app's requests end up at.
curl -sSL -m 60 -A "$UA" -o /tmp/city/bagc.json -w 'status %{http_code} from %{url_effective}\n' "https://api.3dbag.nl/collections/pand"
python3 -c "import json;d=json.load(open('/tmp/city/bagc.json'));print('3DBAG license links:',[(l.get('title'),l.get('href')) for l in d.get('links',[]) if l.get('rel')=='license'], d.get('license'))" || true
