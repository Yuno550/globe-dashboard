#!/usr/bin/env bash
# Checks the building source added in round 7 (b11-cities) as it is served right now:
# one real 1 km square with exactly the address the app asks for
# (crates/server/src/footprints_eu.rs), and the license the publisher's own catalogue
# record states.
# - Vienna: City of Vienna "Baukörpermodell (LOD0.4) Grunddaten aus der Flächen-MZK",
#   WFS layer ogdwien:FMZKBKMOGD on data.wien.gv.at, the St. Stephen's Cathedral square
#   (E1658515709). Licence: the dataset's record on data.gv.at.
# Also prints what the Zurich block model's WFS answers (left out: it could not be
# reached from CI runners), so a later round can see whether that changed.
# Prints how many building parts came back, how many the app would stand up (the same
# rules as the app), the tallest, and the paging counts. An outside site that is out
# (time-out, 429, 5xx) prints SKIP (tools/ci/outside.sh); a wrong answer fails.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
fail=0

VIE='https://data.wien.gv.at/daten/geo?service=WFS&version=2.0.0&request=GetFeature&typeNames=ogdwien:FMZKBKMOGD&outputFormat=json&srsName=EPSG:4326&bbox=48.206333,16.360500,48.218667,16.377000,urn:ogc:def:crs:EPSG::4326&sortBy=SE_SDO_ROWID&count=5000&startIndex=0'
echo "--- Vienna, St. Stephen's Cathedral square E1658515709 (City of Vienna Baukörpermodell)"
if out_get "$D/a" "Vienna square" -sSL -m 120 -A "$UA" "$VIE"; then
  python3 - "$D/a" <<'PY' || fail=1
import json, sys, collections
try:
    v = json.load(open(sys.argv[1]))
except Exception as e:
    print('  not JSON:', e, open(sys.argv[1], 'rb').read(300))
    sys.exit(1)
feats = v.get('features') or []
def num(x):
    try:
        x = float(x)
        return x if x == x else None
    except (TypeError, ValueError):
        return None
def vie(p):
    c = num(p.get('F_KLASSE'))
    if c is None or int(c) not in (11, 14, 19):
        return None
    t = num(p.get('O_KOTE'))
    g = num(p.get('T_KOTE'))
    g = g if g is not None else num(p.get('HOEHE_DGM'))
    return (g, t) if t is not None and g is not None and 0.5 < t - g < 400 else None
ok = [h for h in (vie(x.get('properties') or {}) for x in feats) if h]
print(f'  {len(feats)} building parts, {len(ok)} stood up as blocks; geometry',
      dict(collections.Counter((x.get('geometry') or {}).get('type') for x in feats)))
print('  classes:', dict(collections.Counter((x.get('properties') or {}).get('LAYER') for x in feats)))
print('  paging:', {k: v.get(k) for k in ('numberMatched', 'numberReturned') if k in v})
if ok:
    tall = sorted(t - g for g, t in ok)
    print(f'  tallest {tall[-1]:.1f} m (St. Stephen\'s south tower is about 136 m to its tip), median {tall[len(tall) // 2]:.1f} m')
if feats:
    lon, lat = (feats[0].get('geometry') or {}).get('coordinates', [[[0, 0]]])[0][0][:2] if (feats[0].get('geometry') or {}).get('type') == 'Polygon' else (0, 0)
    print(f'  first corner {lon}, {lat} (longitude first)')
    print('  first:', json.dumps(feats[0].get('properties'), ensure_ascii=False)[:400])
sys.exit(0 if len(ok) > 100 else 1)
PY
fi
echo "--- Vienna: the dataset's record on data.gv.at (licence)"
if out_get "$D/r" "data.gv.at record" -sSL -m 60 -A "$UA" "https://www.data.gv.at/api/hub/repo/datasets/76c2e577-268f-4a93-bccd-7d5b43b14efd.rdf?useNormalizedId=true&locale=de"; then
  grep -o 'creativecommons.org/licenses/[a-z-]*/[0-9.]*' "$D/r" | sort | uniq -c
  grep -o 'Datenquelle: Stadt Wien[^<"]*' "$D/r" | sort -u | head -2
  grep -q 'creativecommons.org/licenses/by/4.0' "$D/r" || { echo "  the record names no CC BY 4.0 licence"; fail=1; }
fi
echo "--- Zurich block model (left out; printed only)"
info=$(curl -sS -m 25 -A "$UA" -o /dev/null -w 'status %{http_code} time %{time_total}s' "https://www.ogd.stadt-zuerich.ch/wfs/geoportal/Bauten___Blockmodell?SERVICE=WFS&REQUEST=GetCapabilities&VERSION=1.1.0" 2>&1)
echo "  Zurich WFS: $(printf '%s' "$info" | tr '\n' ' ')"
out_verdict probe-b11-cities || fail=1
echo "probe-b11-cities: $([ $fail = 0 ] && echo ok || echo FAILED)"
exit $fail
