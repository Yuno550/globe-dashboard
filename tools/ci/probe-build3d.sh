#!/usr/bin/env bash
# Checks the open LoD2 building tiles for Berlin and Bavaria as they are served
# right now: fetches one real Berlin tile (Brandenburg Gate) and one real Munich
# tile (678_5340, on Munich's west side: about 8 MB; the central tiles are 120-160 MB),
# checks the license Bavaria's portal gives LoD2, and prints the CityGML layout the app's reader expects and
# how many buildings each holds. Exits non-zero when a tile that answered holds no
# buildings or isn't readable. A server that is out (no answer, 429 or 5xx, twice)
# is a SKIP; see outside.sh.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
fail=0

count() {
  # $1 file, $2 label
  python3 - "$1" "$2" <<'PY'
import re, sys
t = open(sys.argv[1], 'rb').read().decode('utf-8', 'replace')
label = sys.argv[2]
for tag in ['<bldg:Building ', '<bldg:BuildingPart', '<bldg:lod2Solid', '<bldg:lod2MultiSurface',
            '<bldg:RoofSurface', '<bldg:WallSurface', '<bldg:GroundSurface', '<gml:posList', 'srsName']:
    print(f'  {tag:26s} {t.count(tag)}')
m = re.search(r'srsName="([^"]+)"', t)
print('  first srsName:', m.group(1) if m else None)
n = t.count('<bldg:Building ')
print(f'{label}: {n} buildings')
sys.exit(0 if n > 0 else 1)
PY
}

echo "===== Berlin: ATOM feed"
out_get "$D/atom.xml" "Berlin ATOM" -m 60 -A "$UA" "https://gdi.berlin.de/data/a_lod2/atom/0.atom"
grep -o 'LoD2_[0-9]*_[0-9]*\.zip' "$D/atom.xml" | sort -u | wc -l | xargs echo "tiles listed:"
grep -o '<rights>[^<]*' "$D/atom.xml" | head -1

echo "===== Berlin: tile LoD2_389_5819.zip (Brandenburg Gate)"
if ! out_get "$D/berlin.zip" "Berlin tile" -m 300 -A "$UA" "https://gdi.berlin.de/data/a_lod2/atom/LoD2_389_5819.zip"; then
  : # out now: printed as SKIP above
elif python3 -c "import zipfile,sys; z=zipfile.ZipFile(sys.argv[1]); [print('  member', i.filename, i.file_size) for i in z.infolist()]; z.extractall(sys.argv[2])" "$D/berlin.zip" "$D/berlin"; then
  cat $(find "$D/berlin" -iname '*.gml' -o -iname '*.xml' | head -5) > "$D/berlin.gml"
  count "$D/berlin.gml" "Berlin 389_5819" || fail=1
else
  echo "Berlin tile is not a readable zip"; fail=1
fi

echo "===== Bavaria: Munich's Metalink list (municipality 09162000)"
out_get "$D/m.meta4" "Munich Metalink" -m 60 -A "$UA" "https://geodaten.bayern.de/odd/a/lod2/citygml/meta/metalink/09162000.meta4"
grep -c '<file ' "$D/m.meta4" | xargs echo "files listed:"
grep -o 'https://download1.bayernwolke.de/[^<]*' "$D/m.meta4" | head -2

echo "===== Bavaria: the license the OpenData portal gives LoD2"
out_get "$D/ds.json" "Bavaria dataset list" -m 60 -A "$UA" "https://geodaten.bayern.de/opengeodata/json/opengeodata_datensaetze.json" \
  && { python3 - "$D/ds.json" <<'PY' || fail=1; }
import json, sys
d = json.load(open(sys.argv[1]))
rows = d if isinstance(d, list) else next((v for v in d.values() if isinstance(v, list)), [])
lic = sorted({r.get('produkt_lizenz') for r in rows if isinstance(r, dict) and r.get('produkt_produktname') == 'lod2'})
print('LoD2 license:', lic)
sys.exit(0 if lic and all(l.startswith('CC BY 4.0|') for l in lic) else 1)
PY

echo "===== Bavaria: tile 678_5340.gml (Munich)"
if out_get "$D/munich.gml" "Munich tile" -m 600 -A "$UA" "https://download1.bayernwolke.de/a/lod2/citygml/678_5340.gml"; then
  count "$D/munich.gml" "Munich 678_5340" || fail=1
fi
echo "range requests (the app fetches big tiles in pieces from both hosts):"
out_get /dev/null "download1 range" -m 60 -A "$UA" -r 0-99 "https://download1.bayernwolke.de/a/lod2/citygml/678_5340.gml"
out_get /dev/null "download2 range" -m 60 -A "$UA" -r 0-99 "https://download2.bayernwolke.de/a/lod2/citygml/678_5340.gml"

echo "===== New York: DoITT 3-D Building Model (one citywide zip, not fetched per square)"
curl -sSI -m 60 -A "$UA" "https://s-media.nyc.gov/agencies/oti/DA_WISE_GML.zip" | grep -i 'HTTP/\|content-length\|last-modified' || true

rm -rf "$D"
out_verdict probe-build3d || fail=1
exit $fail
