#!/usr/bin/env bash
# Checks the building source added in round 11 (r11-countries) as it is served right now:
# one real 1 km square with exactly the address the app asks for
# (crates/server/src/footprints_south.rs), and the licence the city's own catalogue states.
# - Belo Horizonte: "Edificação", WFS layer ide_bhgeo:EDIFICACAO on bhmap.pbh.gov.br, the
#   Praça Sete square (E0840910884). Licence: the dataset's record on the city's CKAN.
# Two small requests. An outside site that is out prints SKIP (tools/ci/outside.sh); a wrong answer fails.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
fail=0

BH='https://bhmap.pbh.gov.br/v2/api/idebhgeo/wfs?service=WFS&version=2.0.0&request=GetFeature&typeNames=ide_bhgeo:EDIFICACAO&outputFormat=application/json&srsName=EPSG:4326&sortBy=ID_EDIF&count=2000&startIndex=0&bbox=-19.927000,-43.952000,-19.914667,-43.935500,urn:ogc:def:crs:EPSG::4326'
echo "--- Belo Horizonte, Praça Sete square E0840910884 (Edificação), first page"
if out_get "$D/a" "Belo Horizonte square" -sSL -m 90 -A "$UA" "$BH"; then
  python3 -I - "$D/a" <<'PY' || fail=1
import json, sys
try:
    v = json.load(open(sys.argv[1]))
except Exception as e:
    print('  not JSON:', e, open(sys.argv[1], 'rb').read(300))
    sys.exit(1)
f = v.get('features') or []
P = [x.get('properties') or {} for x in f]
ok = sorted(p['ALT_EST_MODAMDE_MINMDT'] for p in P
            if not p.get('OBSERVACAO_MODAMDE_MINMDT') and (p.get('ALT_EST_MODAMDE_MINMDT') or 0) >= 0.5 and (p.get('COTA_MIN_MDT') or 0) > 500)
print(f"  {len(f)} buildings of {v.get('numberMatched')} in the square, {len(ok)} stood up as blocks")
if ok:
    print(f'  tallest {ok[-1]:.1f} m, median {ok[len(ok) // 2]:.1f} m')
sys.exit(0 if len(ok) > 100 else 1)
PY
fi
echo "--- Belo Horizonte: the dataset's record on the city's open data portal (licence)"
if out_get "$D/r" "dados.pbh.gov.br record" -sSL -m 60 -A "$UA" "https://ckan.pbh.gov.br/api/3/action/package_show?id=edificacao"; then
  python3 -I - "$D/r" <<'PY' || fail=1
import json, sys
r = json.load(open(sys.argv[1]))['result']
print('  ', r.get('title'), '| license:', r.get('license_id'), '|', r.get('license_title'), '| modified:', r.get('metadata_modified'))
if r.get('license_id') != 'cc-by':
    sys.exit('  the record no longer says cc-by')
PY
fi
out_verdict probe-r11-countries || fail=1
echo "probe-r11-countries: $([ $fail = 0 ] && echo ok || echo FAILED)"
exit $fail
