#!/usr/bin/env bash
# Builds the bits a static, clickable preview of the page needs: the
# WebAssembly page, sample data (marked SAMPLE), the Earth pictures and the
# 3D tiles around the default home (New York). Prints them as one base64
# block in the log, so the preview can be put together without the program.
set -euo pipefail
B=$PWD/target/release/globe-dashboard
OUT=/tmp/preview && rm -rf $OUT && mkdir -p $OUT/api/raw $OUT/tex $OUT/tiles

# 1. A live run, only to save the Earth pictures, clouds and 3D tiles.
mkdir -p /tmp/plive && cp $B /tmp/plive/ && cd /tmp/plive
OPEN_BROWSER=false ./globe-dashboard --no-browser --port 8795 > live.log 2>&1 &
LIVE=$!
for i in $(seq 1 60); do curl -sf http://127.0.0.1:8795/api/health >/dev/null && break; sleep 1; done
for i in $(seq 1 60); do
  n=$(curl -sf http://127.0.0.1:8795/api/globe | python3 -c 'import json,sys; print(len(json.load(sys.stdin)["textures"]))' || echo 0)
  [ "$n" = 2 ] && break; sleep 5
done
# Close-up views over Manhattan, so the page asks for the tiles it draws there.
for v in "#v=40.758,-73.985,7.00,0,30.0,50.0" "#v=40.706,-74.011,7.40,0,200.0,55.0" "#v=40.712,-74.006,6.40,0,0.0,35.0"; do
  google-chrome --headless=new --no-sandbox --use-angle=swiftshader --enable-unsafe-swiftshader \
    --window-size=1400,850 --virtual-time-budget=40000 --dump-dom "http://127.0.0.1:8795/$v" >/dev/null 2>&1 || true
done
sleep 60   # the home tiles are kept by a background job that starts after 20 s
kill $LIVE || true
cp -r data/tex/*.jpg $OUT/tex/ 2>/dev/null || true
ls data/tex/clouds/*.png 2>/dev/null | sort | tail -2 | while read f; do cp "$f" $OUT/tex/clouds-$(basename "$f"); done
[ -d data/tiles ] && cp -r data/tiles/. $OUT/tiles/
CLOUDS=$(ls $OUT/tex | sed -n 's/^clouds-\([0-9]*\)\.png$/\1/p' | paste -sd, -)

# 2. The sample data, exactly as the program serves it with --demo.
cd /tmp/plive && rm -rf data
OPEN_BROWSER=false ./globe-dashboard --demo --no-browser --port 8796 > demo.log 2>&1 &
DEMO=$!
for i in $(seq 1 60); do curl -sf http://127.0.0.1:8796/api/health >/dev/null && break; sleep 1; done
curl -sf http://127.0.0.1:8796/api/globe > $OUT/api/globe.json
curl -sf "http://127.0.0.1:8796/api/history?since=0" > $OUT/api/history.json || echo '{}' > $OUT/api/history.json
curl -sf http://127.0.0.1:8796/api/voice/status > $OUT/api/voice-status.json
curl -sf http://127.0.0.1:8796/api/ask/status > $OUT/api/ask-status.json
for id in $(python3 -c 'import json; d=json.load(open("/tmp/preview/api/globe.json")); print(" ".join(sorted({e["id"] for e in d["events"]} | {p["id"] for p in d.get("planes",[])} | {s["id"] for s in d.get("ships",[])})))'); do
  case "$id" in sample-*) curl -sf "http://127.0.0.1:8796/api/raw/$id" > "$OUT/api/raw/$id.txt" || true;; esac
done
kill $DEMO || true

# The preview has the pictures and tiles the live run saved; the events stay the sample.
python3 - "$CLOUDS" <<'PY'
import json, os, sys
p = "/tmp/preview/api/globe.json"
d = json.load(open(p))
assert d["demo"] is True
d["textures"] = sorted(f[:-4] for f in os.listdir("/tmp/preview/tex") if f.endswith(".jpg"))
d["clouds"] = [float(x) for x in sys.argv[1].split(",") if x]
d["city3d"] = True
json.dump(d, open(p, "w"))
print("preview:", len(d["events"]), "events,", d["textures"], "pictures,", len(d["clouds"]), "clouds")
PY

cp -r $GITHUB_WORKSPACE/web/pkg $OUT/pkg
du -sh $OUT/* ; find $OUT/tiles -type f | wc -l
cd /tmp && tar czf preview.tgz preview && ls -la preview.tgz
echo "=====PREVIEW BEGIN"
base64 -w 120 preview.tgz
echo "=====PREVIEW END"

# 3. Put the static preview together and check it starts with no program behind it,
#    served from a sub-folder the way the preview host serves it.
python3 $GITHUB_WORKSPACE/tools/preview/build_site.py /tmp/preview $GITHUB_WORKSPACE/web /tmp/site/sub/preview > /dev/null
(cd /tmp/site && python3 -m http.server 8899 > /dev/null 2>&1) &
SRV=$!
sleep 2
mkdir -p /tmp/pshots
google-chrome --headless=new --no-sandbox --use-angle=swiftshader --enable-unsafe-swiftshader \
  --window-size=1400,850 --virtual-time-budget=20000 --dump-dom "http://127.0.0.1:8899/sub/preview/index.html" > /tmp/pdom.html 2>/dev/null || true
if grep -q "COULD NOT START" /tmp/pdom.html; then grep -o "COULD NOT START[^<]*" /tmp/pdom.html; exit 1; fi
grep -q "SAMPLE DATA" /tmp/pdom.html || { echo "preview did not show the SAMPLE DATA chip"; exit 1; }
n=0
for v in "" "#v=40.712,-74.006,7.00,0,30.0,50.0"; do
  n=$((n+1))
  google-chrome --headless=new --no-sandbox --use-angle=swiftshader --enable-unsafe-swiftshader \
    --hide-scrollbars --window-size=1400,850 --virtual-time-budget=25000 \
    --screenshot=/tmp/pshots/preview$n.png "http://127.0.0.1:8899/sub/preview/index.html$v" 2>/dev/null || true
done
kill $SRV || true
for f in /tmp/pshots/*.png; do
  echo "=====SHOT $(basename "${f%.png}") BEGIN"; base64 -w0 "$f"; echo; echo "=====SHOT END"
done
echo "static preview starts and shows sample data"
