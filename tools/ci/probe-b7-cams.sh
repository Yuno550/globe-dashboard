#!/usr/bin/env bash
# Round 6 b7-cams: TEMPORARY discovery run (prints what candidate official camera lists send).
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
d=$(mktemp -d)
show() {
  name=$1; url=$2
  code=$(curl -sS -L -m 60 -A "$UA" -o "$d/$name" -w '%{http_code} %{content_type} %{size_download}' "$url" 2>&1) || true
  echo "=====DISC $name -> $code"
  head -c 3000 "$d/$name" | tr -d '\000' | iconv -f utf-8 -t utf-8 -c; echo
  echo "----- tail"; tail -c 600 "$d/$name" | iconv -f utf-8 -t utf-8 -c; echo
}
show tainan "https://soa.tainan.gov.tw/Api/Service/Get/4cabeb5d-f234-4cdc-a724-0f5fac90b1de"
show taichung "https://newdatacenter.taichung.gov.tw/api/v1/no-auth/resource.download?rid=6c9f5fd5-d74c-4450-9339-1a00e6cda2e6"
show avo "https://avo-volcview.wr.usgs.gov/ashcam-api/webcamApi/webcams"
show hvo "https://volcanoes.usgs.gov/vsc/api/hvoWebcamsApi/regionsAndCams"
show vda "https://infomobilita.regione.vda.it/"
grep -oiE '(src|href)="[^"]+"' "$d/vda" | head -60
grep -oiE '[a-z0-9/_.:-]*(webcam|telecam|camera)[a-z0-9/_.?=&-]*' "$d/vda" | sort -u | head -40
# One picture from each list that has https picture links.
for f in tainan taichung avo; do
  url=$(grep -oE 'https://[^" ,<>]+\.(jpg|jpeg|png)' "$d/$f" | head -1)
  [ -z "$url" ] && url=$(grep -oE 'https?://[^" ,<>]+' "$d/$f" | grep -viE 'schema|w3.org' | head -3 | tail -1)
  [ -z "$url" ] && continue
  meta=$(curl -sS -L -m 30 -A "$UA" -o "$d/$f.pic" -w '%{http_code} %{content_type} %{size_download}' "$url" 2>&1) || true
  echo "=====PIC $f $url -> $meta first=$(head -c 4 "$d/$f.pic" | od -An -tx1 | tr -d ' \n')"
done
python3 -I - "$d" <<'PY'
import json, sys, os, collections
d = sys.argv[1]
for n in ("tainan", "taichung", "avo", "hvo"):
    try:
        raw = open(os.path.join(d, n), 'rb').read().decode('utf-8-sig', 'replace')
        v = json.loads(raw)
    except Exception as e:
        print(n, "not json", e); continue
    def walk(x, depth=0):
        if isinstance(x, dict):
            print(n, "dict keys", list(x.keys())[:30])
            for k, y in list(x.items())[:3]:
                if isinstance(y, (list, dict)) and depth < 3: walk(y, depth+1)
        elif isinstance(x, list):
            print(n, "list len", len(x))
            if x: walk(x[0], depth+1)
    walk(v)
    if n == "avo":
        items = v if isinstance(v, list) else next((y for y in v.values() if isinstance(y, list)), [])
        for k in ("externalUrl", "faaInd", "newestImage", "imageUrl", "owner", "source"):
            c = collections.Counter(str(i.get(k))[:60] for i in items if isinstance(i, dict))
            print("avo", k, c.most_common(8))
PY
rm -rf "$d"
exit 0
