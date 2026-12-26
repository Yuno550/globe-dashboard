#!/usr/bin/env bash
# Three checks on what the building sources really hold (round 13), with the addresses the app asks for:
# - Berlin, square E1710115470: the app shows exactly 3,000 buildings there. Counts every building
#   of the square's four 1 km tiles on its own, and the square moved a little each way: a cap would
#   stop them at one number too.
# - Belo Horizonte, square E0840910884: how far the city's most common height over a footprint
#   (`ALT_EST_MODAMDE_MINMDT`) lies below its mean and highest one, for slim towers on wide bases,
#   and which other building layers the city's service lists.
# - Japan's PLATEAU catalog: whether a city names more than one building file for a square.
# Ten small requests. A server that is out prints SKIP (tools/ci/outside.sh); a wrong answer fails.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
HERE=$(cd "$(dirname "$0")" && pwd)
fail=0

echo "--- Berlin, square E1710115470, from its own tiles"
got=1
for t in 389_5818 389_5819 390_5818 390_5819; do
  out_get "$D/$t.zip" "Berlin tile $t" -m 120 -A "$UA" "https://gdi.berlin.de/data/a_lod2/atom/LoD2_$t.zip" || got=0
done
[ $got = 1 ] && { python3 -I "$HERE/r13_buildings.py" berlin "$D"/*.zip || fail=1; }

echo "--- Belo Horizonte, square E0840910884"
BH='https://bhmap.pbh.gov.br/v2/api/idebhgeo/wfs?service=WFS&version=2.0.0&request=GetFeature&typeNames=ide_bhgeo:EDIFICACAO&outputFormat=application/json&srsName=EPSG:4326&sortBy=ID_EDIF&count=2000&startIndex=START&bbox=-19.927000,-43.952000,-19.914667,-43.935500,urn:ogc:def:crs:EPSG::4326'
got=1
for s in 0 2000; do
  out_get "$D/bh$s.json" "Belo Horizonte page from $s" -sSL -m 120 -A "$UA" "${BH/START/$s}" || got=0
done
[ $got = 1 ] && { python3 -I "$HERE/r13_buildings.py" bh "$D"/bh*.json || fail=1; }
if out_get "$D/caps.xml" "Belo Horizonte layer list" -sSL -m 120 -A "$UA" 'https://bhmap.pbh.gov.br/v2/api/idebhgeo/wfs?service=WFS&version=2.0.0&request=GetCapabilities'; then
  grep -oE '<(wfs:)?Name>[^<]*' "$D/caps.xml" | sed 's/.*>//' | sort -u > "$D/names"
  echo "  $(wc -l < "$D/names") layers; about buildings or heights: $(grep -iE 'edif|altur|altim|pavim|gabarito|volum|telhad|cobertura|predi|torre|constru|mde|mds|mdt' "$D/names" | tr '\n' ' ')"
fi
for l in EDIFICACAO_DESTAQUE PROJETO_EDIFICACAO_LICENCIADO; do
  out_get "$D/l.json" "Belo Horizonte layer $l" -sSL -m 60 -A "$UA" "https://bhmap.pbh.gov.br/v2/api/idebhgeo/wfs?service=WFS&version=2.0.0&request=GetFeature&typeNames=ide_bhgeo:$l&outputFormat=application/json&srsName=EPSG:4326&count=1" \
    && python3 -I -c 'import json,sys; v=json.load(open(sys.argv[1])); f=v["features"][0]; print("  ", v.get("numberMatched"), "features,", f["geometry"]["type"], "with", {k: type(x).__name__ for k, x in f["properties"].items()})' "$D/l.json"
done
echo "--- PLATEAU: does a city list one square's buildings in more than one file?"
for box in 139.60,35.60,139.85,35.80 135.40,34.60,135.60,34.75; do
  if out_get "$D/cat.json" "PLATEAU catalog $box" -sSL -m 120 -A "$UA" "https://api.plateauview.mlit.go.jp/datacatalog/citygml/r:$box?types=bldg"; then
    python3 -I "$HERE/r13_buildings.py" plateau "$D/cat.json" || fail=1
  fi
done
rm -rf "$D"
out_verdict probe-r13-buildings || fail=1
echo "probe-r13-buildings: $([ $fail = 0 ] && echo ok || echo FAILED)"
exit $fail
