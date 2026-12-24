#!/usr/bin/env bash
# Live check of the rain radar picture (NOAA NWS, MRMS mosaic): what the service says about
# itself, its newest time, and what one small picture holds. A server that is out is skipped.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
S="https://mapservices.weather.noaa.gov/eventdriven/rest/services/radar/radar_base_reflectivity_time/ImageServer"
dir=$(mktemp -d)

get() { # name url
  local info
  info=$(curl -sS -L -m 90 -A "$UA" -o "$dir/$1" -w '%{http_code} %{size_download} %{content_type} %{time_total}s' "$2" 2>&1)
  echo "===== $1 $info"
  if out_now "$info"; then echo "SKIP: the radar server is out"; exit 0; fi
}

get about "$S?f=json"
t=$(python3 -I - "$dir/about" <<'PY'
import json, sys, time
d = json.load(open(sys.argv[1]))
for k in ("copyrightText", "serviceDescription", "bandCount", "pixelType", "maxImageWidth", "maxImageHeight", "timeInfo"):
    print(k, "=", str(d.get(k))[:1500], file=sys.stderr)
t = d["timeInfo"]["timeExtent"][1]
print("newest picture is", round((time.time() * 1000 - t) / 60000), "minutes old", file=sys.stderr)
print(int(t))
PY
) || exit 1
# Each region has its own mosaics and times. The app asks for the newest time they all share
# (sources/radar.rs); the picture of the lower 48 states must not come back empty then.
get catalog "$S/query?where=1%3D1&outFields=idp_subset,idp_validtime&returnGeometry=false&orderByFields=idp_validtime%20DESC&resultRecordCount=40&f=json"
service_t=$t
t=$(python3 -I - "$dir/catalog" <<'PY'
import json, sys, time
last = {}
for f in json.load(open(sys.argv[1]))["features"]:
    a = f["attributes"]
    last[a["idp_subset"]] = max(last.get(a["idp_subset"], 0), a["idp_validtime"])
print("newest per region, minutes old:", {k: round((time.time() * 1000 - v) / 60000, 1) for k, v in last.items()}, file=sys.stderr)
last.pop("GUAM", None)
main = last["CONUS"]
print(int(min(v for v in last.values() if main - v <= 20 * 60000)))
PY
) || exit 1
echo "the service's own newest time $service_t, the time all regions share $t"
for box in "conus -125,24,-66,50" "alaska -170,54,-130,71" "hawaii -161,18,-154,23"; do
  set -- $box
  get "$1" "$S/exportImage?bbox=$2&bboxSR=4326&imageSR=4326&format=png32&transparent=true&f=image&size=300,150&time=$t"
done
# An empty 300 x 150 picture is about 250 bytes; it is never dry over the whole lower 48 states.
[ "$(stat -c %s "$dir/conus")" -gt 1000 ] || { echo "the lower 48 states came back empty"; exit 1; }
Q="bbox=-178,10,-56,71&bboxSR=4326&imageSR=4326&format=png32&transparent=true&interpolation=RSP_NearestNeighbor&f=image"
get small "$S/exportImage?$Q&size=976,488&time=$t"
get big "$S/exportImage?$Q&size=3904,1952&time=$t"
file "$dir/small" "$dir/big"
python3 -I - "$dir/small" <<'PY' || exit 1
import struct, sys, zlib, collections
b = open(sys.argv[1], "rb").read()
assert b[:8] == b"\x89PNG\r\n\x1a\n", b[:300]
i, idat, plte, trns = 8, b"", b"", b""
while i < len(b):
    n, k = struct.unpack(">I4s", b[i:i + 8]); c = b[i + 8:i + 8 + n]; i += 12 + n
    if k == b"IHDR": w, h, depth, kind = struct.unpack(">IIBB", c[:10])
    if k == b"IDAT": idat += c
    if k == b"PLTE": plte = c
    if k == b"tRNS": trns = c
print("size", w, h, "depth", depth, "colour type", kind)
ch = {6: 4, 2: 3, 3: 1, 0: 1, 4: 2}[kind]
raw, rows, prev = zlib.decompress(idat), [], bytearray(w * ch)
for y in range(h):
    f, line = raw[y * (w * ch + 1)], bytearray(raw[y * (w * ch + 1) + 1:(y + 1) * (w * ch + 1)])
    for x in range(len(line)):
        a = line[x - ch] if x >= ch else 0; u = prev[x]; q = prev[x - ch] if x >= ch else 0
        if f == 1: p = a
        elif f == 2: p = u
        elif f == 3: p = (a + u) // 2
        elif f == 4:
            e = a + u - q; pa, pb, pc = abs(e - a), abs(e - u), abs(e - q)
            p = a if pa <= pb and pa <= pc else u if pb <= pc else q
        else: p = 0
        line[x] = (line[x] + p) & 255
    rows.append(line); prev = line
n = collections.Counter(tuple(r[x:x + ch]) for r in rows for x in range(0, w * ch, ch))
print(len(n), "colours; most common:", n.most_common(24))
if ch == 4:
    wet = sum(v for k, v in n.items() if k[3] > 0)
    print(f"echo on {100 * wet / (w * h):.2f}% of the picture")
PY
echo "=====SHOT radar-raw BEGIN"; base64 -w0 "$dir/small"; echo; echo "=====SHOT END"
