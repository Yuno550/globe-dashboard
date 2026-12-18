#!/usr/bin/env bash
# Live check for the map sources added in round 1 ("maps" helper): the USGS
# aerial photo cache used under the close-up view in the US, and the zoom-3
# terrain tiles the globe's relief picture is built from. Prints what each
# official address sends now; exits non-zero when either answers with something
# that isn't a picture. A server that is out (no answer, 429 or 5xx, twice) is a
# SKIP; see outside.sh.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
fail=0
mkdir -p /tmp/maps

pic() { # name url
  local name=$1 url=$2 out="/tmp/maps/$1" magic
  out_get "$out" "$name" -L -m 60 -A "$UA" "$url" || return 0
  magic=$(head -c 4 "$out" 2>/dev/null | od -An -tx1 | tr -d ' \n')
  echo "  magic=$magic"
  case "$magic" in
    ffd8ff*|89504e47) return 0 ;;
    *) echo "not a JPEG or PNG"; head -c 300 "$out"; echo; return 1 ;;
  esac
}

echo "##### USGS The National Map, USGS Imagery Only (aerial photos, US)"
# Lower Manhattan at zoom 15 (ArcGIS order: level/row/column) and zoom 16.
pic usgs15 "https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/15/12321/9649" || fail=1
# Same host: only asked when the first answered, so one host being out counts once.
[ "$OUT_SKIPPED" = 0 ] && { pic usgs16 "https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/16/24642/19298" || fail=1; }
curl -sS -m 30 -A "$UA" "https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer?f=pjson" \
  | python3 -c "import json,sys;d=json.load(sys.stdin);print('copyright:',d.get('copyrightText'));l=d['tileInfo']['lods'];print('levels',l[0]['level'],'to',l[-1]['level'])" \
  || echo "service description unreadable"

echo "##### Terrain Tiles on AWS, zoom 3 (globe relief)"
pic t3 "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/3/2/3.png" || fail=1
OUT_KEEP=$OUT_SKIPPED OUT_KEEPN=$OUT_CHECKED
pic t3eu "https://elevation-tiles-prod-eu.s3.eu-central-1.amazonaws.com/terrarium/3/5/2.png" || echo "EU copy not answering (backup only)"
OUT_SKIPPED=$OUT_KEEP OUT_CHECKED=$OUT_KEEPN # the EU copy is a backup only: not counted
ls -la /tmp/maps
out_verdict probe-maps || fail=1
exit $fail
