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
madrid-pic|https://informo.madrid.es/cameras/Camara06303.jpg
quebec-window|https://www.quebec511.info/Carte/Fenetres/FenetreVideo.html?id=3887
nrw-collection|https://ogc-api.nrw.de/3dg/v1/collections/building?f=json
3dbag-root|https://api.3dbag.nl/
3dbag-collections|https://api.3dbag.nl/collections
3dbag-items|https://api.3dbag.nl/collections/pand/items?bbox=121000,487000,121200,487200&limit=2
swiss-tiles|https://3d.geo.admin.ch/ch.swisstopo.swissbuildings3d.3d/v1/tileset.json
LIST
echo "=====RAW quebec-window"
curl -sS -L -m 40 -A "$UA" https://www.quebec511.info/Carte/Fenetres/FenetreVideo.html?id=3887 | grep -io '[a-z0-9_./?=&:-]*\(camera\|image\|jpg\|mp4\|m3u8\|ashx\|api\)[a-z0-9_./?=&:-]*' | sort -u | head -40
echo "=====RAW 3dbag-items"
curl -sS -L -m 40 -A "$UA" "https://api.3dbag.nl/collections/pand/items?bbox=121000,487000,121200,487200&limit=1" | head -c 4000; echo
