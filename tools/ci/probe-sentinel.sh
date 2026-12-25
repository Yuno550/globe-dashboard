#!/usr/bin/env bash
# Live check of the Sentinel-2 pictures: what Earth Search (Element 84) lists for one small
# place, and how the picture file on the AWS open data bucket is laid out. Four small
# requests; the picture itself (over 200 MB) is never downloaded, only pieces of it.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights/0.3 (personal dashboard)"
S="https://earth-search.aws.element84.com/v1"
dir=$(mktemp -d)
bad=0

out_get "$dir/coll" "collection" -m 60 -A "$UA" "$S/collections/sentinel-2-l2a" && python3 -I - "$dir/coll" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
print("  license:", d.get("license"), "|", [(l["rel"], l["href"]) for l in d.get("links", []) if l["rel"] in ("license", "about", "cite-as")])
print("  providers:", [(p["name"], p.get("roles")) for p in d.get("providers", [])])
PY
# Lisbon, the newest pictures with little cloud.
q='%7B%22eo%3Acloud_cover%22%3A%7B%22lt%22%3A30%7D%7D'
if out_get "$dir/items" "search" -m 60 -A "$UA" "$S/search?collections=sentinel-2-l2a&bbox=-9.20,38.70,-9.10,38.75&limit=4&sortby=-properties.datetime&query=$q"; then
  python3 -I - "$dir/items" "$dir/url" <<'PY' || bad=1
import json, sys
d = json.load(open(sys.argv[1]))
f = d["features"]
print("  items:", len(f), [(x["id"], x["properties"]["datetime"], x["properties"]["eo:cloud_cover"], x["properties"].get("s2:nodata_pixel_percentage")) for x in f])
x = f[0]
print("  assets:", list(x["assets"]))
slim = {k: x[k] for k in ("id", "bbox", "geometry")}
slim["properties"] = x["properties"]
slim["assets"] = {k: x["assets"][k] for k in ("visual", "thumbnail") if k in x["assets"]}
print("  item:", json.dumps(slim, separators=(",", ":")))
open(sys.argv[2], "w").write(x["assets"]["visual"]["href"])
PY
  url=$(cat "$dir/url")
  if out_get "$dir/head" "first 64 KB" -m 60 -A "$UA" -r 0-65535 "$url"; then
    python3 -I - "$dir/head" <<'PY' || bad=1
import base64, struct, sys
b = open(sys.argv[1], "rb").read()
print("  bytes:", len(b), "magic:", b[:8].hex())
at, n, end = struct.unpack("<I", b[4:8])[0], 0, 0
size = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 7: 1, 12: 8, 16: 8}
while at and at < len(b) and n < 9:
    cnt = struct.unpack_from("<H", b, at)[0]
    tags = {}
    for i in range(cnt):
        t, ty, c, v = struct.unpack_from("<HHII", b, at + 2 + 12 * i)
        big = c * size.get(ty, 1) > 4
        tags[t] = (ty, c, v)
        if big: end = max(end, v + c * size.get(ty, 1))
    print("  ifd", n, "at", at, {k: tags[k] for k in (254, 256, 257, 258, 259, 262, 277, 284, 317, 322, 323, 324, 325, 33550, 33922, 34735) if k in tags})
    end = max(end, at + 6 + 12 * cnt)
    at = struct.unpack_from("<I", b, at + 2 + 12 * cnt)[0]
    n += 1
print("  tables end at", end)
print("  tables:", base64.b64encode(b[:end]).decode())
PY
  fi
fi
out_verdict sentinel || bad=1
exit $bad
