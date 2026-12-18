#!/usr/bin/env bash
# CI helper (not shipped): what Live Traffic NSW's and the City of Surrey's camera
# picture links answer to a HEAD request, the same check the app makes when it
# reads their lists (sources/cameras.rs, judge). Prints a count per answer and
# fails only if a list that answered can't be read. A list server that is out
# (no answer, 429 or 5xx, twice) is a SKIP; see outside.sh.
set -uo pipefail
. "$(dirname "$0")/outside.sh"
T=$(mktemp -d)
fail=0
check() { # $1 name, $2 file with one picture link per line
  echo "=====PICS $1: $(wc -l < "$2") links, first 40 checked"
  head -40 "$2" | while read -r u; do
    curl -s -o /dev/null -I -m 15 -w '%{http_code} %{content_type}\n' "$u" | cut -d';' -f1
  done | sort | uniq -c
}
if out_get $T/nsw.json "nsw list" -m 60 https://data.livetraffic.com/cameras/traffic-cam.json; then
python3 -c 'import json,sys; print("\n".join(f["properties"]["href"] for f in json.load(open(sys.argv[1]))["features"] if f.get("properties",{}).get("href")))' $T/nsw.json > $T/nsw.txt 2>/dev/null \
  && check nsw $T/nsw.txt || { echo "FAIL nsw: list not readable"; fail=1; }
fi
if out_get $T/sry.json "surrey list" -m 60 "https://services5.arcgis.com/YRpe0VKTJytZSSIB/arcgis/rest/services/Traffic%20Cameras/FeatureServer/0/query?where=1%3D1&outFields=IMAGE&f=json"; then
python3 -c 'import json,sys; print("\n".join(a["attributes"]["IMAGE"] for a in json.load(open(sys.argv[1]))["features"] if a["attributes"].get("IMAGE")))' $T/sry.json > $T/sry.txt 2>/dev/null \
  && check surrey $T/sry.txt || { echo "FAIL surrey: list not readable"; fail=1; }
fi
echo "200 image/* = kept; 200 text/html, 404 or 410 = left off; anything else = kept"
# Two lists: both out at once is more likely this runner's network.
[ "$OUT_SKIPPED" -ge 2 ] && { echo "probe-setup: both list servers were out at once"; fail=1; }
exit $fail
