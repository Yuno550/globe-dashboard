#!/usr/bin/env bash
# Checks the open LoD2 building tiles for Brandenburg (GeoBasis-DE/LGB) and
# Mecklenburg-Vorpommern (GeoBasis-DE/M-V) as they are served right now:
# fetches one real tile per provider (Potsdam and Rostock), prints the CityGML
# layout the app's reader expects, how many buildings it holds and the years in
# its creation dates (M-V's credit carries the year), checks the license both
# providers state, and shows what each host answers for a tile that doesn't
# exist and for a byte-range request (the app asks for one first).
# Exits non-zero when a tile that answered holds no buildings or isn't readable.
# A server that is out (no answer, 429 or 5xx, twice) is a SKIP; see outside.sh.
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
for tag in ['<bldg:Building ', '<bldg:BuildingPart', '<bldg:lod1Solid', '<bldg:lod2Solid', '<bldg:lod2MultiSurface',
            '<bldg:RoofSurface', '<bldg:WallSurface', '<bldg:GroundSurface', '<gml:posList', '<gml:pos>', 'xlink:href']:
    print(f'  {tag:26s} {t.count(tag)}')
m = re.search(r'srsName="([^"]+)"', t)
print('  first srsName:', m.group(1) if m else None)
years = sorted({y for y in re.findall(r'creationDate>(\d{4})', t)})
print('  creation years:', years[:3], '...', years[-3:])
m = re.search(r'<gml:posList[^>]*>([^<]{0,120})', t)
print('  first posList:', m.group(1).strip() if m else None)
n = t.count('<bldg:Building ')
print(f'{label}: {n} buildings')
sys.exit(0 if n > 0 else 1)
PY
}

tile() {
  # $1 url, $2 name, $3 label: fetch, unzip, count
  out_get "$D/$2.zip" "$3 tile" -m 300 -A "$UA" -D "$D/$2.h" "$1" || return 0
  grep -i '^last-modified\|^content-length\|^accept-ranges' "$D/$2.h"
  if python3 -c "import zipfile,sys; z=zipfile.ZipFile(sys.argv[1]); [print('  member', i.filename, i.file_size) for i in z.infolist()]; z.extractall(sys.argv[2])" "$D/$2.zip" "$D/$2"; then
    find "$D/$2" \( -iname '*.gml' -o -iname '*.xml' \) -print0 | xargs -0 cat > "$D/$2.gml"
    count "$D/$2.gml" "$3" || fail=1
  else
    echo "$3 is not a readable zip; first bytes:"; head -c 300 "$D/$2.zip"; echo; fail=1
  fi
}

missing() {
  # $1 url, $2 label: what the host answers for a tile it doesn't have
  curl -sS -m 60 -A "$UA" -o "$D/miss" -w "$2: status %{http_code} bytes %{size_download} type %{content_type}\n" "$1" || true
  head -c 200 "$D/miss" | tr -c '[:print:]\n' '.'; echo
}

ranged() {
  # $1 url, $2 label
  curl -sS -m 60 -A "$UA" -r 0-0 -D "$D/r.h" -o /dev/null -w "$2 range 0-0: status %{http_code} bytes %{size_download}\n" "$1" || true
  grep -i '^content-range' "$D/r.h" || echo "  (no Content-Range)"
}

BB="https://data.geobasis-bb.de/geobasis/daten/3d_gebaeude/lod2_gml"
echo "===== Brandenburg: license in LGB's LoD2 WFS capabilities"
curl -sS -m 60 -A "$UA" -o "$D/caps.xml" "https://isk.geobasis-bb.de/ows/gebaeudelod2_wfs?SERVICE=WFS&REQUEST=GetCapabilities" || true
grep -o 'Datenlizenz Deutschland[^<;]*' "$D/caps.xml" | head -2
grep -o 'GeoBasis-DE/LGB[^<;]*' "$D/caps.xml" | head -2
echo "===== Brandenburg: tile lod2_33368-5806.zip (Potsdam)"
tile "$BB/lod2_33368-5806.zip" bb "Brandenburg 368-5806"
missing "$BB/lod2_33390-5819.zip" "Brandenburg tile inside Berlin (none expected)"
ranged "$BB/lod2_33368-5806.zip" "Brandenburg"

MV="https://www.geodaten-mv.de/dienste/gebaeude_download?index=0&dataset=8397b554-5cb9-4274-8be8-c20490d9a6e8&file="
echo "===== M-V: ATOM dataset feed"
out_get "$D/mv.atom" "M-V ATOM" -m 120 -A "$UA" "https://www.geodaten-mv.de/dienste/gebaeude_atom?type=dataset&id=8397b554-5cb9-4274-8be8-c20490d9a6e8"
grep -o 'lod2_33_[0-9]*_[0-9]*_2_gml\.zip' "$D/mv.atom" | sort -u | wc -l | xargs echo "tiles listed:"
grep -c 'lod2_33_312_5996_2_gml.zip' "$D/mv.atom" | xargs echo "Rostock tile 312_5996 listed:"
grep -o '<updated>[^<]*' "$D/mv.atom" | head -2
curl -sS -m 60 -A "$UA" "https://www.geodaten-mv.de/dienste/gebaeude_atom" | grep -o '<rights>[^<]*' | head -1 | cut -c1-400
echo "===== M-V: tile lod2_33_312_5996_2_gml.zip (Rostock)"
tile "${MV}lod2_33_312_5996_2_gml.zip" mv "M-V 312_5996"
missing "${MV}lod2_33_330_6100_2_gml.zip" "M-V tile in the Baltic Sea (none expected)"
ranged "${MV}lod2_33_312_5996_2_gml.zip" "M-V"

rm -rf "$D"
out_verdict probe-cities2 || fail=1
exit $fail
