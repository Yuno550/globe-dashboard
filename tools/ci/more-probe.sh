#!/usr/bin/env bash
# Checks candidate open feeds for more countries: status, size, the shape of the
# records, which hosts the picture links point at, and one picture per feed.
set -u
UA="globe-dashboard (+https://github.com/Yuno550/globe-dashboard)"
mkdir -p /tmp/more
show() {
  python3 - "$1" <<'PY'
import json, re, sys, collections
p = sys.argv[1]
raw = open(p, 'rb').read()
t = raw.decode('utf-8', 'replace')
urls = re.findall(r'https?://[^\s"<>\'\\]+', t)
hosts = collections.Counter(re.sub(r'^(https?://[^/]+).*', r'\1', u) for u in urls)
print('URL hosts:', hosts.most_common(8))
pics = [u for u in urls if re.search(r'\.(jpe?g|png|gif|webp)(\?|$)', u, re.I)]
print('picture links:', len(pics), pics[:4])
try:
    v = json.loads(raw)
except Exception:
    print(t[:4000])
    sys.exit(0)
def trim(x):
    if isinstance(x, dict):
        return {k: trim(w) for k, w in list(x.items())[:40]}
    if isinstance(x, list):
        return [trim(w) for w in x[:2]] + ([f"... {len(x)} items"] if len(x) > 2 else [])
    if isinstance(x, str):
        return x[:200]
    return x
print(json.dumps(trim(v), indent=1, ensure_ascii=False)[:6000])
PY
}
while IFS='|' read -r name url; do
  [ -z "$name" ] && continue
  out="/tmp/more/$name"
  code=$(curl -sS -L -m 60 -A "$UA" -o "$out" -w '%{http_code} %{size_download} %{content_type} %{url_effective}' "$url" 2>&1)
  echo "=====CAT $name $code"
  show "$out"
  pic=$(python3 -c "
import re,sys
t=open('$out','rb').read().decode('utf-8','replace')
m=re.findall(r'https?://[^\s\"<>\'\\\\]+\.(?:jpe?g|png|gif|webp)', t, re.I)
print(m[0] if m else '')")
  if [ -n "$pic" ]; then
    echo "-----PIC $pic"
    curl -sS -L -m 30 -A "$UA" -o /tmp/more/pic -w '%{http_code} %{size_download} %{content_type}\n' "$pic"
    file /tmp/more/pic
    https="${pic/http:/https:}"
    if [ "$https" != "$pic" ]; then
      echo "-----PIC over https $https"
      curl -sS -L -m 30 -A "$UA" -o /tmp/more/pic -w '%{http_code} %{size_download} %{content_type}\n' "$https"
      file /tmp/more/pic
    fi
  fi
done <<'LIST'
spain-dgt|https://nap.dgt.es/datex2/v3/dgt/DevicePublication/camaras_datex2_v36.xml
madrid|https://datos.madrid.es/egob/catalogo/202088-0-trafico-camaras.kml
quebec|https://ws.mapserver.transports.gouv.qc.ca/swtq?service=wfs&version=2.0.0&request=getfeature&typename=ms:infos_cameras&outfile=Camera&srsname=EPSG:4326&outputformat=geojson
singapore|https://api.data.gov.sg/v1/transport/traffic-images
nrw-items|https://ogc-api.nrw.de/3dg/v1/collections/building/items?f=json&bbox=6.955,50.935,6.965,50.945&limit=3
nrw-cityjson|https://ogc-api.nrw.de/3dg/v1/collections/building/items?f=cityjson&bbox=6.955,50.935,6.965,50.945&limit=3
nrw-api|https://ogc-api.nrw.de/3dg/v1/api?f=json
pdok-items|https://api.pdok.nl/kadaster/3d-basisvoorziening/ogc/v1/collections/basisbestand_gebouwen/items?f=json&bbox=4.89,52.37,4.895,52.373&limit=3
pdok-tiles|https://api.pdok.nl/kadaster/3d-basisvoorziening/ogc/v1/collections/gebouwen/3dtiles?f=json
swiss-tiles|https://3d.geo.admin.ch/ch.swisstopo.swissbuildings3d.3d/v1/tileset.json
LIST
