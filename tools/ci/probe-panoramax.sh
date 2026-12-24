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
out_get "$dir/instances" "instances" -L -m 60 -A "$UA" "$A/instances"
cat "$dir/instances" | python3 -I -c '
import json, sys
for i in json.load(sys.stdin)["instances"]:
    c = i.get("configuration") or {}
    print(i["name"], i["url"], (c.get("license") or {}).get("id"), ",".join(c.get("pages") or []) or "-")
' > "$dir/list"
cat "$dir/list"
# Blurring is a setting of each instance, so read what the two used by this app say about it
# themselves. A page's address answers with its list of languages; the text is one link further.
while read -r name url _ pages; do
  case $name in osm-fr|ign) ;; *) continue;; esac
  for p in ${pages//,/ }; do
    case $p in -|custom-banner) continue;; esac
    curl -sS -L -m 20 -A "$UA" -o "$dir/langs" "$url/api/pages/$p" || continue
    text=$(python3 -I -c '
import json, sys
from urllib.parse import urljoin
l = {x["language"]: next(k["href"] for k in x["links"] if k.get("rel") == "self") for x in json.load(open(sys.argv[1]))["languages"]}
print(urljoin(sys.argv[2], l.get("en") or l.get("fr") or next(iter(l.values()))))
' "$dir/langs" "$url/api/pages/$p") || { head -c 400 "$dir/langs"; echo; continue; }
    curl -sS -L -m 20 -A "$UA" -o "$dir/page" -w "  $name $p: $text status %{http_code} bytes %{size_download}\n" "$text" || continue
    python3 -I -c '
import html, re, sys
t = open(sys.argv[1], errors="replace").read()
t = re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", " ", t)))
hits = list(re.finditer(r"blur|flout|anonymi", t, re.I))
for m in hits[:5]:
    print("  says:", sys.argv[2], "|", t[max(0, m.start() - 200):m.end() + 200])
if not hits:
    print("  says nothing about blurring:", sys.argv[2])
' "$dir/page" "$name $p"
  done
done < "$dir/list"
n=0
for place in "paris 2.3522,48.8566" "lyon 4.8357,45.7640" "brussels 4.3517,50.8467" "madrid -3.7038,40.4168" "newyork -73.9857,40.7484"; do
  set -- $place
  lon=${2%,*}; lat=${2#*,}
  box=$(python3 -c "print('%.5f,%.5f,%.5f,%.5f' % ($lon-0.0025,$lat-0.0018,$lon+0.0025,$lat+0.0018))")
  if out_get "$dir/$1" "$1" -m 60 -A "$UA" "$A/search?bbox=$box&limit=12"; then
    python3 -I - "$dir/$1" "$n" <<'PY'
import collections, json, re, sys
from urllib.parse import urlparse
d = json.load(open(sys.argv[1]))
f = d.get("features", [])
print("  pictures:", len(f), "keys:", list(d))
print("  licenses:", collections.Counter(x["properties"].get("license") for x in f))
print("  picture hosts:", collections.Counter(urlparse(a["href"]).hostname for x in f for a in x.get("assets", {}).values()))
# One whole picture entry per instance, without the camera's own EXIF block and the
# markings drawn on the picture: the samples in crates/server/src/photos.rs come from here.
seen = set()
for x in f:
    via = next((l.get("instance_name") for l in x["links"] if l["rel"] == "via"), "?")
    if via in seen: continue
    seen.add(via)
    x["properties"].pop("exif", None)
    x["properties"].pop("annotations", None)
    # Some accounts are named with an email address: not printed in this public log.
    print("  sample from", via + ":", re.sub(r"[\w.%+-]+@[\w.-]+", "(address hidden)", json.dumps(x, ensure_ascii=False, separators=(",", ":"))))
PY
    [ $? = 0 ] || exit 1
    n=$((n+1))
  fi
done
out_verdict panoramax
