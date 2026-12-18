#!/usr/bin/env bash
# TEMPORARY (checker for b7-cams): why main's Geneva camera check failed
# (an HTTP 406 on the list once, a 0-byte picture once). Prints only.
set -u
APPUA="northern-lights/0.3 (personal dashboard)"
CURLUA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
LIST='https://ge.ch/terags/rest/services/SITG/INFOMOB_CAMERA_TEMPS_REEL/MapServer/0/query?where=1%3D1&outFields=NOM,DIRECTION,LABEL1,IMAGE&outSR=4326&f=json'
d=$(mktemp -d)
try() { # label ua accept url
  local o="$d/x"
  local m
  m=$(curl -sS -L -m 40 -A "$2" -H "Accept: $3" -D "$d/h" -o "$o" -w '%{http_code} %{size_download} %{content_type}' "$4" 2>&1) || true
  echo "  [$1] $m first=$(head -c 4 "$o" 2>/dev/null | od -An -tx1 | tr -d ' \n') server=$(grep -i '^server:' "$d/h" | tail -1 | tr -d '\r')"
}
echo "=====DIAG geneva list"
for i in 1 2 3; do
  try "curl default */*" "$CURLUA" "*/*" "$LIST"
  try "app list accept" "$APPUA" "application/json, application/xml, text/xml, text/plain, */*" "$LIST"
  try "json only" "$APPUA" "application/json" "$LIST"
  try "no accept header" "$APPUA" "" "$LIST"
  sleep 3
done
curl -sS -m 40 -A "$APPUA" -o "$d/list" "$LIST" || true
python3 -I - "$d/list" > "$d/imgs" <<'PY'
import json, sys
try:
    v = json.load(open(sys.argv[1], 'rb'))
except Exception as e:
    print("#", e); sys.exit(0)
for f in v.get('features', []):
    a = f.get('attributes', {})
    print(a.get('IMAGE'), '|', a.get('NOM'), '|', f.get('geometry'))
PY
echo "=====DIAG geneva records"
cat "$d/imgs"
echo "=====DIAG geneva pictures (app picture accept / */* / HEAD)"
grep -o '^https://[^ ]*' "$d/imgs" | while read -r u; do
  echo " $u"
  try "app pic accept" "$APPUA" "image/jpeg, image/png, image/gif, image/webp" "$u"
  try "*/*" "$APPUA" "*/*" "$u"
  echo "  [HEAD app accept] $(curl -sS -I -m 20 -A "$APPUA" -H 'Accept: image/jpeg, image/png, image/gif, image/webp' "$u" 2>&1 | grep -i '^HTTP\|^content-length\|^content-type\|^last-modified' | tr -d '\r' | tr '\n' ' ')"
done
rm -rf "$d"
echo "=====DIAG geneva done"
