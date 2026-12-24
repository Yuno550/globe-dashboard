#!/usr/bin/env bash
# TEMPORARY look at what the dam source sends; replaced before this branch is done.
set -u
S=https://services.arcgis.com/xOi1kZaI0eWDREZv/ArcGIS/rest/services/NTAD_Dams/FeatureServer/0
curl -sS -m 60 "$S?f=json" | python3 -I -c "import json,sys;v=json.load(sys.stdin);[print(f['name'],json.dumps(f['domain'])) for f in v['fields'] if f.get('domain') and f['name'] in ('primaryPurposeId','primaryDamTypeId','operationalStatusId')];print('drawing',json.dumps(v.get('drawingInfo'))[:300], v.get('advancedQueryCapabilities',{}).get('supportsPagination'))"
n() { echo "$1: $(curl -sS -m 60 -G "$S/query" --data-urlencode "where=$1" -d returnCountOnly=true -d f=json)"; }
n "nidHeight>=100"; n "nidHeight>=150"; n "nidStorage>=100000"; n "nidHeight>=100 OR nidStorage>=100000"; n "nidHeight>=150 OR nidStorage>=250000"
curl -sS -m 60 -G "$S/query" --data-urlencode "where=nidHeight>=600" -d outFields=nidId,name,otherNames,riverName,state,primaryPurposeId,purposeIds,primaryDamTypeId,nidHeight,nidStorage,yearCompleted,isAssociatedStructureId,operationalStatusId,dataUpdated -d outSR=4326 -d geometryPrecision=5 -d f=geojson; echo
curl -sSL -m 60 https://doi.org/10.21949/1529016 -o dd -w '%{http_code} %{content_type} %{url_effective}\n'; head -c 300 dd; echo
