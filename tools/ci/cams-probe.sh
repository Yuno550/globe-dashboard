#!/usr/bin/env bash
# Prints what each public camera catalog sends right now: status, size and the
# shape of the first records. Used to check the parsers against the real feeds.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
mkdir -p /tmp/cams
while IFS='|' read -r name url; do
  [ -z "$name" ] && continue
  out="/tmp/cams/$name"
  code=$(curl -sS -L -m 40 -A "$UA" -o "$out" -w '%{http_code} %{size_download} %{content_type}' "$url" 2>&1)
  echo "=====CAT $name $code"
  python3 - "$out" <<'PY'
import json, sys
p = sys.argv[1]
raw = open(p, 'rb').read()
try:
    v = json.loads(raw)
except Exception:
    print(raw[:3000].decode('utf-8', 'replace'))
    sys.exit(0)
def trim(x, d=0):
    if isinstance(x, dict):
        return {k: trim(w, d + 1) for k, w in list(x.items())[:40]}
    if isinstance(x, list):
        return [trim(w, d + 1) for w in x[:2]] + ([f"... {len(x)} items"] if len(x) > 2 else [])
    if isinstance(x, str):
        return x[:200]
    return x
print(json.dumps(trim(v), indent=1)[:6000])
PY
done <<'LIST'
caltrans-d4|https://cwwp2.dot.ca.gov/data/d4/cctv/cctvStatusD04.json
tfl|https://api.tfl.gov.uk/Place/Type/JamCam
digitraffic|https://tie.digitraffic.fi/api/weathercam/v1/stations
drivebc|https://www.drivebc.ca/api/webcams/
ontario511|https://511on.ca/api/v2/get/cameras?format=json&lang=en
nsw|https://data.livetraffic.com/cameras/traffic-cam.json
calgary|https://data.calgary.ca/resource/k7p9-kppz.json?$limit=3
wsdot|https://data.wsdot.wa.gov/travelcenter/Cameras.json
toronto|https://opendata.toronto.ca/transportation/tmc/rescucameraimages/Data/tmcearthcameras.json
dgt-spain|https://nap.dgt.es/datex2/v3/dgt/DevicePublication/camaras_datex2_v37.xml
singapore|https://api.data.gov.sg/v1/transport/traffic-images
hk|https://static.data.gov.hk/td/traffic-snapshot-images/code/Traffic_Camera_Locations_En.xml
iceland|https://gagnaveita.vegagerdin.is/api/vefmyndavelar2014_1
catalonia|https://www.gencat.cat/transit/opendata/cameres.xml
norway|https://ogckart-sn1.atlas.vegvesen.no/ogc/features/v1/collections/datex_3_1:CctvSimple/items?f=application/geo%2Bjson&limit=3
estonia|https://tarktee.transpordiamet.ee/api/v1/datex/roadCameraLocations
nyc|https://webcams.nyctmc.org/api/cameras
austin|https://data.austintexas.gov/resource/b4k4-adkb.json?$limit=3
LIST

# Pictures that came back as something else in the app's own check.
echo "=====PIC nsw"
curl -s -m 30 -A "northern-lights/0.3 (personal dashboard)" -H 'accept: image/jpeg, image/png, image/gif, image/webp' -D - -o pic.bin \
  "https://webcams.transport.nsw.gov.au/livetraffic-webcams/cameras/5_ways_miranda.jpeg" | head -20
head -c 400 pic.bin | strings | head -20
echo "=====PIC nsw (browser accept)"
curl -s -m 30 -A "Mozilla/5.0" -D - -o pic.bin "https://webcams.transport.nsw.gov.au/livetraffic-webcams/cameras/5_ways_miranda.jpeg" | head -12
file pic.bin
echo "=====WSDOT first bytes with the app's accept"
curl -s -m 30 -H 'accept: application/json, application/geo+json' https://data.wsdot.wa.gov/travelcenter/Cameras.json | head -c 64 | xxd | head -4
