#!/usr/bin/env bash
# Live check of the directions server (OSRM run by FOSSGIS): what a drive, a bike ride and a
# walk look like, and what it says when there is no way there. It is a volunteer-run server that
# asks for no heavy use, so each run asks one of the four, by turns (a second time, half a minute
# later, only when it was out).
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights/0.3 (+https://github.com/Yuno550/globe-dashboard)"
S="https://routing.openstreetmap.de"
dir=$(mktemp -d)
bad=0

ask() { # name server lon,lat;lon,lat
  OUT_SLEEP=30 out_get "$dir/$1" "$1" -m 40 -A "$UA" "$S/$2/route/v1/driving/$3?overview=full&geometries=geojson&steps=true&alternatives=false" || return
  python3 -I - "$dir/$1" "$1" <<'PY' || bad=1
import json, sys
d = json.load(open(sys.argv[1]))
print(sys.argv[2], "code:", d.get("code"), d.get("message", ""))
if d.get("code") == "Ok":
    r = d["routes"][0]
    print("  metres:", r["distance"], "seconds:", r["duration"], "points:", len(r["geometry"]["coordinates"]), "steps:", len(r["legs"][0]["steps"]))
    print("  way:", [(s["maneuver"]["type"], s["maneuver"].get("modifier", ""), s["name"]) for s in r["legs"][0]["steps"]][:12])
    assert r["distance"] > 0 and r["duration"] > 0
PY
}

turn=$((${GITHUB_RUN_NUMBER:-0} % 4))
case $turn in
  # City Hall Park to Union Square, New York.
  0) ask car routed-car "-74.0060,40.7128;-73.9904,40.7359" ;;
  1) ask bike routed-bike "-74.0060,40.7128;-73.9904,40.7359" ;;
  2) ask foot routed-foot "-74.0060,40.7128;-73.9904,40.7359" ;;
  # Across the Atlantic there is no road: it says "Ok" with a drive that starts in Portugal,
  # which the app turns away (directions.rs).
  3) ask none routed-car "-74.0060,40.7128;-9.1393,38.7223" ;;
esac
out_verdict directions || bad=1
exit $bad
