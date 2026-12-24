#!/usr/bin/env bash
# Checks Germany's North Rhine-Westphalia buildings (Geobasis NRW's OGC API) as they are
# served right now, with exactly the address the app asks for (crates/server/src/opencity.rs):
# - which formats the server says it offers (CityJSON went away in December 2026, which
#   answered 400 to every request until the app moved to CityGML),
# - the Cologne Cathedral square, page 1: it must hold 250 buildings with LoD2 shapes,
# - what it sends past the last building: a whole, empty answer.
# A server that is out prints SKIP (tools/ci/outside.sh); a refusal or a wrong answer fails.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
fail=0
PAGE='https://ogc-api.nrw.de/3dg/v1/collections/building/items?f=citygml&bbox=6.950000,50.933333,6.962500,50.941667&limit=250&offset=0'
if out_get "$D/c" "NRW collection" -m 60 -A "$UA" "https://ogc-api.nrw.de/3dg/v1/collections/building?f=json"; then
  python3 - "$D/c" <<'PY' || fail=1
import json, sys
d = json.load(open(sys.argv[1]))
ls = d.get('links', [])
print('  item formats:', sorted({l.get('type') for l in ls if l.get('rel') == 'items'}))
print('  data from:', d.get('extent', {}).get('temporal', {}).get('interval'), '| license:', [l.get('title') for l in ls if l.get('rel') == 'license'])
PY
fi
check() { # file, buildings expected
  python3 - "$1" "$2" <<'PY'
import re, sys
t = open(sys.argv[1], 'rb').read().decode('utf-8', 'replace')
n = t.count('<bldg:Building ')
print(f'  {n} buildings, {t.count("<bldg:BuildingPart ")} parts, {t.count("<bldg:RoofSurface")} roof faces, crs {sorted(set(re.findall("srsName=.([^ >]*?).[ >]", t)))}')
whole = t.rstrip().endswith('</core:CityModel>')
if not whole or n != int(sys.argv[2]):
    print('  wrong answer:', repr(t[:300]))
    sys.exit(1)
PY
}
if out_get "$D/p" "NRW, Cologne Cathedral square" --compressed -m 120 -A "$UA" "$PAGE"; then check "$D/p" 250 || fail=1; fi
if out_get "$D/e" "NRW, past its last building" --compressed -m 60 -A "$UA" "${PAGE%offset=0}offset=500000"; then check "$D/e" 0 || fail=1; fi
out_verdict probe-nrw || fail=1
echo "probe-nrw: $([ $fail = 0 ] && echo ok || echo FAILED)"
exit $fail
