#!/usr/bin/env bash
# TEMPORARY look at what the sources send; replaced before this branch is done.
set -u
UA="northern-lights/0.3 (personal dashboard)"
d=$(mktemp -d)
curl -sS -m 60 -A "$UA" https://overpass-api.de/api/status | grep -v -i 'connected as' | head
q='[out:json][timeout:170][maxsize:268435456];(way["communication"="line"]["submarine"="yes"];way["communication"="line"]["location"="underwater"];way["telecom"="line"]["submarine"="yes"];way["seamark:type"="cable_submarine"];way["power"="cable"]["submarine"="yes"];way["power"="cable"]["location"="underwater"];);out tags geom;'
curl -sS -m 220 -A "$UA" -o $d/cables.json -w 'cables %{http_code} %{size_download} %{time_total}s\n' --data-urlencode "data=$q" https://overpass-api.de/api/interpreter
sleep 45
q='[out:json][timeout:170][maxsize:268435456];(nwr["telecom"="data_center"];nwr["building"="data_center"];);out tags center;'
curl -sS -m 220 -A "$UA" -o $d/dc.json -w 'dc %{http_code} %{size_download} %{time_total}s\n' --data-urlencode "data=$q" https://overpass-api.de/api/interpreter
python3 -I - $d <<'PY'
import json,sys,collections,lzma,base64,textwrap
d=sys.argv[1]
def show(name,b):
    s=base64.b64encode(lzma.compress(b)).decode()
    print(f"=====DATA {name} BEGIN",len(b),len(s))
    print("\n".join(textwrap.wrap(s,30000)))
    print("=====DATA END")
for n in ("cables","dc"):
    try: v=json.load(open(f"{d}/{n}.json"))
    except Exception as e: print(n,"unreadable",open(f"{d}/{n}.json",errors="replace").read(600)); continue
    print(n,v.get("osm3s"),v.get("remark"),len(v["elements"]))
    keep=[]
    for e in v["elements"]:
        t=e.get("tags",{}); 
        t={k:x for k,x in t.items() if not any(w in k for w in ("contact","phone","email","addr"))}
        o=[e["type"][0]+str(e["id"]),t]
        if "geometry" in e: o.append([[round(p["lat"],4),round(p["lon"],4)] for p in e["geometry"] if p])
        else: c=e.get("center",e); o.append([round(c.get("lat",0),5),round(c.get("lon",0),5)])
        keep.append(o)
    show(n,json.dumps({"base":v["osm3s"],"e":keep},ensure_ascii=False,separators=(",",":")).encode())
PY
S=https://services.arcgis.com/xOi1kZaI0eWDREZv/ArcGIS/rest/services/NTAD_Dams/FeatureServer
curl -sS -m 60 "$S/0?f=json" | python3 -I -c "import json,sys;v=json.load(sys.stdin);print(json.dumps({k:v.get(k) for k in ('name','description','copyrightText','maxRecordCount','editingInfo','serviceItemId')}));print([(f['name'],f['type'],f['alias']) for f in v['fields']])"
curl -sS -m 60 "https://www.arcgis.com/sharing/rest/content/items/7215635eed4241099d9b26a84ac9d6fa?f=json" | python3 -I -c "import json,sys;v=json.load(sys.stdin);print({k:v.get(k) for k in ('title','owner','licenseInfo','accessInformation','description','modified')})"
for h in 0 50 100 150 200 300; do echo "height>=$h: $(curl -sS -m 60 "$S/0/query?where=NID_HEIGHT%3E%3D$h&returnCountOnly=true&f=json")"; done
echo "all: $(curl -sS -m 60 "$S/0/query?where=1%3D1&returnCountOnly=true&f=json")"
curl -sS -m 60 "$S/0/query?where=1%3D1&outFields=*&resultRecordCount=2&outSR=4326&f=geojson"; echo
for u in https://nid.sec.usace.army.mil/ https://nid.sec.usace.army.mil/api/nation/csv; do curl -sS -m 30 -r 0-1500 --max-filesize 3000000 -o $d/x -w "%{http_code} %{content_type} $u\n" "$u"; head -c 1200 $d/x; echo; done
