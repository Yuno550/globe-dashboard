#!/usr/bin/env bash
# Discovery pass (round 7, b11-cities): what the Vienna and Zurich building services send.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
D=$(mktemp -d)
show() { # label url bytes
  OUT_SLEEP=2 out_get "$D/a" "$1" -sSL -m 45 -A "$UA" "$2" || return 0
  echo "  --- first $3 bytes:"; head -c "$3" "$D/a"; echo
}
VIE="https://data.wien.gv.at/daten/geo"
show "Vienna WFS capabilities (BKM part)" "$VIE?service=WFS&request=GetCapabilities&version=1.1.0" 400
grep -o '<FeatureType><Name>ogdwien:FMZKBKMOGD</Name>.\{0,1500\}' "$D/a" | head -c 1600; echo
show "Vienna BKM describe" "$VIE?service=WFS&version=1.1.0&request=DescribeFeatureType&typeName=ogdwien:FMZKBKMOGD" 3000
show "Vienna BKM json 4326" "$VIE?service=WFS&version=1.1.0&request=GetFeature&typeName=ogdwien:FMZKBKMOGD&outputFormat=json&srsName=EPSG:4326&maxFeatures=3" 3000
show "Vienna BKM json bbox Stephansdom" "$VIE?service=WFS&version=2.0.0&request=GetFeature&typeNames=ogdwien:FMZKBKMOGD&outputFormat=json&srsName=EPSG:4326&bbox=48.2075,16.371,48.2095,16.375,urn:ogc:def:crs:EPSG::4326&count=5" 4000
show "Vienna BKM hits Stephansdom square" "$VIE?service=WFS&version=2.0.0&request=GetFeature&typeNames=ogdwien:FMZKBKMOGD&resultType=hits&bbox=48.204,16.363,48.2125,16.3775,urn:ogc:def:crs:EPSG::4326" 800
ZH="https://www.ogd.stadt-zuerich.ch/wfs/geoportal/Bauten___Blockmodell"
show "Zurich WFS capabilities" "$ZH?SERVICE=WFS&REQUEST=GetCapabilities&VERSION=1.1.0" 6000
show "Zurich describe" "$ZH?SERVICE=WFS&REQUEST=DescribeFeatureType&VERSION=1.1.0" 6000
for t in bauten_blockmodell_2d BAUTEN_BLOCKMODELL_2D; do
  for f in geojson GeoJSON application/json; do
    show "Zurich $t $f 4326" "$ZH?SERVICE=WFS&VERSION=1.1.0&REQUEST=GetFeature&TYPENAME=$t&OUTPUTFORMAT=$f&SRSNAME=EPSG:4326&MAXFEATURES=3" 3000
  done
  show "Zurich $t gml" "$ZH?SERVICE=WFS&VERSION=1.1.0&REQUEST=GetFeature&TYPENAME=$t&MAXFEATURES=2" 3000
done
show "Zurich catalogue" "https://data.stadt-zuerich.ch/api/3/action/package_show?id=geo_bauten___blockmodell" 3000
show "Vienna catalogue" "https://www.data.gv.at/api/hub/repo/datasets/76c2e577-268f-4a93-bccd-7d5b43b14efd.jsonld" 1500
out_verdict probe-b11-cities || true
exit 0
