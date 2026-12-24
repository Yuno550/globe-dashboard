#!/usr/bin/env bash
# Live check of Panoramax street-level photos: what the shared catalogue sends around a few
# places, the license and author each picture carries, and where the pictures are kept.
# Small, targeted searches only, as https://explore.panoramax.fr/llms.txt asks.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
A="https://api.panoramax.xyz/api"
dir=$(mktemp -d)

out_get "$dir/llms" "rules for programs" -L -m 60 -A "$UA" "https://explore.panoramax.fr/llms.txt" && cat "$dir/llms"
out_get "$dir/instances" "instances" -L -m 60 -A "$UA" "$A/instances" && head -c 6000 "$dir/instances"; echo
n=0
for place in "paris 2.3522,48.8566" "lyon 4.8357,45.7640" "brussels 4.3517,50.8467" "madrid -3.7038,40.4168" "newyork -73.9857,40.7484"; do
  set -- $place
  lon=${2%,*}; lat=${2#*,}
  box=$(python3 -c "print('%.5f,%.5f,%.5f,%.5f' % ($lon-0.0025,$lat-0.0018,$lon+0.0025,$lat+0.0018))")
  if out_get "$dir/$1" "$1" -m 60 -A "$UA" "$A/search?bbox=$box&limit=12"; then
    python3 -I - "$dir/$1" "$n" <<'PY'
import collections, json, sys
from urllib.parse import urlparse
d = json.load(open(sys.argv[1]))
f = d.get("features", [])
print("  pictures:", len(f), "keys:", list(d))
print("  licenses:", collections.Counter(x["properties"].get("license") for x in f))
print("  picture hosts:", collections.Counter(urlparse(a["href"]).hostname for x in f for a in x.get("assets", {}).values()))
if f and sys.argv[2] == "0":
    print("  first picture, whole:", json.dumps(f[0], ensure_ascii=False)[:9000])
for x in f[:3]:
    print("  sample:", json.dumps({"providers": x.get("providers"), "links": x.get("links"), "p": {k: v for k, v in x["properties"].items() if k != "exif"}}, ensure_ascii=False)[:2500])
PY
    [ $? = 0 ] || exit 1
    n=$((n+1))
  fi
done
out_verdict panoramax
