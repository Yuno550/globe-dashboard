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
sg-v2|https://api-open.data.gov.sg/v2/real-time/api/traffic-images
LIST
python3 -m pip install -q pyproj || true
python3 tools/ci/more_probe.py
