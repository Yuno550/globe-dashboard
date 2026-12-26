#!/usr/bin/env bash
# Checks the building source added in round 12 (r12-zurich) as it is served right now:
# swisstopo's swissBUILDINGS3D 3.0 Beta. Asks its download service for the map sheets at
# the Grossmünster square (E1648415083) with the app's own address (crates/server/src/swiss.rs),
# asks for one byte of the newest CityGML sheet (the live feeds check downloads the whole
# one, through the app), and prints what swisstopo's terms page says on use and credit.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
fail=0
echo "--- Zurich: the sheets at the Grossmünster square"
if out_get "$D/l" "sheet list" -sSL -m 60 -A "$UA" "https://data.geo.admin.ch/api/stac/v0.9/collections/ch.swisstopo.swissbuildings3d_3_0/items?bbox=8.537500,47.366667,8.550000,47.375000&limit=100"; then
  python3 - "$D/l" > "$D/url" <<'PY' || fail=1
import json, sys
v = json.load(open(sys.argv[1]))
best = ("", "")
for f in v["features"]:
    files = [a["href"] for k, a in f["assets"].items() if k.endswith(".citygml.zip")]
    print("  ", f["id"], [k.split("5728.")[-1] for k in f["assets"]], file=sys.stderr)
    if f["id"].count("_") == 4 and files:
        best = max(best, (f["id"], files[0]))
if not best[1]:
    sys.exit("no CityGML sheet in the list")
print(best[1])
PY
  if [ -s "$D/url" ] && out_get "$D/b" "newest sheet, first bytes" -sS -m 60 -A "$UA" -r 0-1 -D "$D/h" "$(cat "$D/url")"; then
    cat "$D/url"; grep -i '^content-range' "$D/h"
    curl -sSL -m 60 -A "$UA" "https://data.geo.admin.ch/api/stac/v0.9/collections/ch.swisstopo.swissbuildings3d_3_0/items?bbox=8.448,47.32,8.626,47.435&limit=100" -o "$D/all" || true
    python3 - "$D/all" "$UA" <<'PY' || true
import json, sys, urllib.request
best = {}
for f in json.load(open(sys.argv[1]))["features"]:
    files = [a["href"] for k, a in f["assets"].items() if k.endswith(".citygml.zip")]
    p = f["id"].split("_")
    if len(p) == 5 and files:
        best[p[4]] = max(best.get(p[4], ("", "")), (p[3], files[0]))
for s, (y, u) in sorted(best.items()):
    r = urllib.request.urlopen(urllib.request.Request(u, method="HEAD", headers={"User-Agent": sys.argv[2]}), timeout=30)
    print("   sheet", s, y, round(int(r.headers["Content-Length"]) / 1e6), "MB")
PY
    [ "$(head -c 2 "$D/b")" = PK ] || { echo "  the sheet isn't a zip"; fail=1; }
  fi
fi
echo "--- swisstopo's terms (printed only)"
curl -sSL -m 40 -A "$UA" "https://www.swisstopo.admin.ch/ogd-conditions" 2>&1 | python3 -c "
import html, re, sys
t = re.sub(r'<(script|style).*?</\1>', ' ', sys.stdin.read(), flags=re.S)
t = re.sub(r'\s+', ' ', html.unescape(re.sub('<[^>]+>', ' ', t)))
i = t.find('distributed')
print('  ', re.sub(r'\S+@\S+', '(address hidden)', t[max(0, i - 400):i + 1500]) if i >= 0 else 'the page gave no readable terms (%d characters)' % len(t))"
out_verdict probe-r12-zurich || fail=1
echo "probe-r12-zurich: $([ $fail = 0 ] && echo ok || echo FAILED)"
exit $fail
