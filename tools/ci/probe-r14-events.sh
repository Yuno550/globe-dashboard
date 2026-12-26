#!/usr/bin/env bash
# Live check of the round 14 map sources: plate boundaries, the storm outlook, US alert areas, GDELT's
# export files and shipwrecks. This log is public: counts and field names only for GDELT and wrecks,
# never an actor, a headline address or a person.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights/0.3 (personal dashboard)"
dir=$(mktemp -d)
bad=0
root=$(cd "$(dirname "$0")/../.." && pwd)
raw=https://raw.githubusercontent.com/fraxen/tectonicplates/master

echo "--- license words, from each source's own page"
say() { # label url pattern
  curl -sL -m 40 -A "$UA" "$2" -o "$dir/page" || true
  echo "$1 ($2, $(stat -c %s "$dir/page" 2>/dev/null) bytes):"
  python3 -I -c "
import html,re,sys
t=open(sys.argv[1],encoding='utf-8',errors='replace').read()
t=re.sub(r'(?is)<(script|style).*?</\1>',' ',t); t=re.sub(r'\s+',' ',html.unescape(re.sub(r'<[^>]+>',' ',t)))
t=re.sub(r'[\w.+-]+@[\w.-]+','(address hidden)',t)
last=-999; n=0
for m in re.finditer(sys.argv[2],t,re.I):
    if m.start()-last<350: continue
    last=m.start(); n+=1
    print('   ...',t[max(0,m.start()-200):m.start()+350])
    if n==3: break
print('   matches:',n)" "$dir/page" "$3" || true
}
say plates "$raw/LICENSE.md" "attribution license"
say plates "$raw/README.md" "attribution|license|credit"
say gdelt "https://www.gdeltproject.org/about.html" "unlimited and unrestricted"
say wikidata "https://www.wikidata.org/wiki/Wikidata:Licensing" "CC0|Public Domain Dedication"
say nws "https://www.weather.gov/disclaimer" "public domain"
say spc "https://www.spc.noaa.gov/misc/about.html" "public domain|disclaimer"
say emodnet "https://emodnet.ec.europa.eu/geonetwork/srv/api/records/e965088b-a265-4517-84df-c49b156af8a7/formatters/xml" "creativecommons|limitations on public|citation"

echo "--- plate boundaries"
out_get "$dir/steps" "plate steps" -m 60 "$raw/GeoJSON/PB2002_steps.json" &&
out_get "$dir/plates" "plate names" -m 60 "$raw/GeoJSON/PB2002_plates.json" && {
  python3 -I -c "
import collections,json,sys
d=json.load(open(sys.argv[1]))['features']; print('steps:',len(d)); print(d[0]); print(collections.Counter(f['properties']['STEPCLASS'] for f in d)); print(collections.Counter(f['geometry']['type'] for f in d)); print(sorted({f['properties']['PLATEBOUND'] for f in d})[:8])
p=json.load(open(sys.argv[2]))['features']; print('plates:',len(p),p[0]['properties'])" "$dir/steps" "$dir/plates"
  if python3 -I "$root/tools/data/plates.py" "$dir/steps" "$dir/plates" > "$dir/plates.txt"; then
    wc "$dir/plates.txt"
    if cmp -s "$dir/plates.txt" "$root/web/data/plates.txt"; then echo "web/data/plates.txt is what the source gives now"; else
      echo "=====PLATES BEGIN"; gzip -9c "$dir/plates.txt" | base64 -w 4000; echo "=====PLATES END"; fi
  else bad=1; fi
}

echo "--- storm outlook"
for d in 1 2 3; do
  out_get "$dir/spc" "outlook day $d" -m 40 -A "$UA" "https://www.spc.noaa.gov/products/outlook/day${d}otlk_cat.nolyr.geojson" && python3 -I -c "
import json,sys
v=json.load(open(sys.argv[1]))
for f in v['features']:
    g=f['geometry'] or {}; print('  ',{k:x for k,x in f['properties'].items() if k!='FORECASTER'},g.get('type'),len(g.get('coordinates') or g.get('geometries') or []),str(g.get('coordinates'))[:90])" "$dir/spc"
done

echo "--- US alerts"
out_get "$dir/al" "alerts api" -m 60 -A "$UA" "https://api.weather.gov/alerts/active?status=actual&message_type=alert,update" && python3 -I -c "
import collections,json,sys
f=json.load(open(sys.argv[1]))['features']; print('  api alerts:',len(f),'with a shape:',sum(bool(x['geometry']) for x in f)); print('  ',sorted(f[0]['properties']) if f else '')" "$dir/al"
W=https://mapservices.weather.noaa.gov/eventdriven/rest/services/WWA/watch_warn_adv/MapServer
out_get "$dir/w" "alert map" -m 40 -A "$UA" "$W/1?f=json" && python3 -I -c "
import json,sys
d=json.load(open(sys.argv[1])); print('  ',d.get('name'),d.get('geometryType'),'max',d.get('maxRecordCount'),d.get('supportedQueryFormats'),[(f['name'],f['type'][13:]) for f in d.get('fields',[])],'|',d.get('copyrightText'))" "$dir/w"
out_get "$dir/wq" "alert areas" -m 90 -A "$UA" -w '%{http_code} %{size_download} bytes %{time_total} s' "$W/1/query?where=1%3D1&outFields=*&outSR=4326&geometryPrecision=3&maxAllowableOffset=0.02&f=geojson" && python3 -I -c "
import collections,json,sys
d=json.load(open(sys.argv[1])); f=d.get('features',[]); print('  areas:',len(f),{k:v for k,v in d.items() if k!='features'})
print('  ',[x['properties'] for x in f[:2]])
print('  ',collections.Counter((x['properties'].get('prod_type'),x['properties'].get('phenom'),x['properties'].get('sig')) for x in f).most_common(30))
print('  shapes:',collections.Counter((x['geometry'] or {}).get('type') for x in f),'cap ids:',len({x['properties'].get('cap_id') for x in f}))" "$dir/wq"

echo "--- GDELT"
for h in https://data.gdeltproject.org https://storage.googleapis.com/data.gdeltproject.org; do
  echo "$h -> $(curl -s -m 30 -A "$UA" -o "$dir/last" -w '%{http_code} %{size_download} %{errormsg}' "$h/gdeltv2/lastupdate.txt")"
  sed -E 's/^([0-9]+) [0-9a-f]+ /\1 /' "$dir/last" 2>/dev/null | head -3
done
stamp=$(grep -oE '[0-9]{14}\.export' "$dir/last" | head -1 | cut -c1-14)
if [ -n "$stamp" ]; then
  : > "$dir/list"; at=$(date -u -d "${stamp:0:8} ${stamp:8:2}:${stamp:10:2}" +%s); size=0; miss=0
  for i in $(seq 0 95); do
    s=$(date -u -d "@$((at - i * 900))" +%Y%m%d%H%M%S)
    if curl -sf -m 30 -A "$UA" -o "$dir/z.zip" "https://storage.googleapis.com/data.gdeltproject.org/gdeltv2/$s.export.CSV.zip"; then
      size=$((size + $(stat -c %s "$dir/z.zip"))); unzip -p "$dir/z.zip" >> "$dir/list"
    else miss=$((miss + 1)); fi
  done
  echo "  24 hours of export files: $size bytes, $miss missing"
  python3 -I - "$dir/list" <<'PY' || bad=1
import collections, sys
rows = [l.rstrip("\n").split("\t") for l in open(sys.argv[1], encoding="utf-8", errors="replace")]
C = collections.Counter
print("  events:", len(rows), "columns:", C(len(r) for r in rows))
v = [r for r in rows if len(r) == 61 and r[28] in ("18", "19", "20")]
print("  violent:", len(v), "root events:", sum(r[25] == "1" for r in v), "codes:", C(r[26] for r in v).most_common())
print("  place kinds:", C(r[51] for r in v), "no position:", sum(not r[56] for r in v), "with a link:", sum(r[60].startswith("http") for r in v))
k = [r for r in v if r[25] == "1" and r[51] in "2345" and r[56] and (r[28] in ("19", "20") or r[27] == "183")]
print("  kept:", len(k), "places:", len({(r[56], r[57]) for r in k}), "with 2+ articles:", len({(r[56], r[57]) for r in k if int(r[33]) > 1}), "country:", C(r[53] for r in k).most_common(12))
print("  a kept row without its actors and place:", {n: k[0][n] for n in (1, 25, 26, 27, 28, 29, 31, 32, 33, 51, 53, 59)} if k else "")
print("  event day against file day:", C(r[1] == r[59][:8] for r in k))
PY
fi

echo "--- shipwrecks"
Q='SELECT ?w ?name (SAMPLE(?c) AS ?at) (MIN(?d) AS ?when) WHERE { ?w wdt:P31/wdt:P279* wd:Q852190; wdt:P625 ?c. OPTIONAL { ?w rdfs:label ?name. FILTER(LANG(?name)="en") } OPTIONAL { ?w p:P793 [ps:P793 wd:Q906512; pq:P585 ?d] } } GROUP BY ?w ?name'
out_get "$dir/wd" "Wikidata wrecks" -m 100 -A "$UA" -H 'Accept: application/sparql-results+json' -G --data-urlencode "query=$Q" "https://query.wikidata.org/sparql" && python3 -I -c "
import json,sys
b=json.load(open(sys.argv[1]))['results']['bindings']; print('  Wikidata wrecks:',len(b),'named:',sum('name' in x for x in b),'dated:',sum('when' in x for x in b)); print('  ',b[:2])" "$dir/wd"
E1=https://ows.emodnet-humanactivities.eu/wfs
out_get "$dir/ed" "EMODnet fields" -m 60 "$E1?service=WFS&version=2.0.0&request=DescribeFeatureType&typeNames=emodnet:heritageshipwrecks&outputFormat=application/json" && head -c 3000 "$dir/ed"; echo
out_get "$dir/ew" "EMODnet wrecks" -m 200 "$E1?service=WFS&version=2.0.0&request=GetFeature&typeNames=emodnet:heritageshipwrecks&outputFormat=application/json&srsName=EPSG:4326" && python3 -I - "$dir/ew" <<'PY'
import collections, json, os, sys
f = json.load(open(sys.argv[1]))["features"]
print("  EMODnet wrecks:", len(f), os.path.getsize(sys.argv[1]), "bytes", (f[0]["geometry"] or {}).get("type"))
for k in f[0]["properties"]:
    v = [x["properties"].get(k) for x in f]
    full = [x for x in v if x not in (None, "", " ")]
    c = collections.Counter(str(x)[:50] for x in full)
    # Values only where few differ (a kind or a source); free text may name people.
    print("  ", k, len(full), "different:", len(c), "longest:", max((len(str(x)) for x in full), default=0), c.most_common(12) if len(c) < 60 else "")
print("   rows naming wrecksite:", sum("wrecksite" in json.dumps(x["properties"]).lower() for x in f))
PY
out_verdict "round 14 map sources" || bad=1
exit $bad
