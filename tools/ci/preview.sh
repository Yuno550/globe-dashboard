#!/usr/bin/env bash
# Builds the bits a static, clickable preview of the page needs: the
# WebAssembly page, a recording of the real live feeds made here (the page
# shows when it was recorded), the Earth pictures and the 3D tiles around the
# default home (New York) and a few cities. Prints them as one base64 block in
# the log, so the preview can be put together without the program.
set -euo pipefail
B=$PWD/target/release/northern-lights
OUT=/tmp/preview && rm -rf $OUT && mkdir -p $OUT/api/raw $OUT/tex $OUT/tiles

# 1. A live run: it records what the feeds send (RECORD_TO) and saves the Earth
#    pictures, clouds and 3D tiles.
mkdir -p /tmp/plive && cp $B /tmp/plive/ && cd /tmp/plive
# No wildlife sightings: the bundle is printed into a public log, and they name people and places.
WILDLIFE=false OPEN_BROWSER=false FETCH_AHEAD=false RECORD_TO=/tmp/plive/rec.json RECORD_AFTER=90 ./northern-lights --no-browser --port 8795 > live.log 2>&1 &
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
# A few more cities, saved straight through the app: the streets and buildings
# around each centre, and the coarser map and hills around them.
python3 - > /tmp/citytiles.txt <<'PY2'
import math
cities = {"London": (51.5074, -0.1278), "Paris": (48.8566, 2.3522), "Tokyo": (35.6812, 139.7671), "San Francisco": (37.7880, -122.4075),
          "Chicago": (41.8827, -87.6233), "Dubai": (25.1972, 55.2744), "Sydney": (-33.8568, 151.2153), "Hong Kong": (22.2830, 114.1588),
          "Rome": (41.8902, 12.4922)}
def tile(lat, lon, z):
    n = 2 ** z
    r = math.radians(lat)
    return int((lon + 180) / 360 * n), int((1 - math.log(math.tan(r) + 1 / math.cos(r)) / math.pi) / 2 * n)
for name, (lat, lon) in cities.items():
    plan = [("vt", 14, 1), ("vt", 13, 1), ("vt", 12, 1), ("vt", 11, 0), ("vt", 10, 0), ("terrain", 12, 1), ("terrain", 11, 0), ("terrain", 10, 0)]
    for kind, z, r in plan:
        cx, cy = tile(lat, lon, z)
        for dx in range(-r, r + 1):
            for dy in range(-r, r + 1):
                print(f"{kind}/{z}/{cx + dx}/{cy + dy}")
    if name == "Tokyo":
        # Ground height under the real 3D buildings saved below.
        cx, cy = tile(lat, lon, 14)
        for dx in range(-1, 2):
            for dy in range(-1, 2):
                print(f"terrain/14/{cx + dx}/{cy + dy}")
    for z in range(5, 9):
        cx, cy = tile(lat, lon, z)
        print(f"ground/{z}/{cx}/{cy}")
PY2
ok=0; bad=0
while read t; do
  code=$(curl -s -o /dev/null -w '%{http_code}' -m 60 "http://127.0.0.1:8795/tiles/$t")
  if [ "$code" = 200 ]; then ok=$((ok+1)); else bad=$((bad+1)); echo "city tile $t -> $code"; fi
done < /tmp/citytiles.txt
echo "city tiles saved: $ok, missing: $bad"
# Real 3D buildings (PLATEAU, PDL1.0) for the four 1 km squares around Tokyo Station.
mkdir -p $OUT/tiles/city
for c in 53394610 53394611 53394620 53394621; do
  code=$(curl -s -o /tmp/square.bin -w '%{http_code}' -m 300 "http://127.0.0.1:8795/city/$c")
  echo "city square $c -> $code $(stat -c %s /tmp/square.bin) bytes"
  [ "$code" = 200 ] && cp /tmp/square.bin $OUT/tiles/city/$c
done
sleep 30   # the home tiles are kept by a background job that starts after 20 s
for i in $(seq 1 90); do [ -s rec.json ] && break; curl -sf http://127.0.0.1:8795/api/globe > /dev/null || true; sleep 5; done
kill $LIVE || true
grep "Recorded" live.log || true
test -s rec.json || { echo "the live run made no recording"; tail -30 live.log; exit 1; }
python3 $GITHUB_WORKSPACE/tools/ci/recording_summary.py rec.json
cp -r data/tex/*.jpg $OUT/tex/ 2>/dev/null || true
ls data/tex/clouds/*.png 2>/dev/null | sort | tail -2 | while read f; do cp "$f" $OUT/tex/clouds-$(basename "$f"); done
[ -d data/tiles ] && cp -r data/tiles/. $OUT/tiles/
echo '["New York", "London", "Paris", "Tokyo", "San Francisco", "Chicago", "Dubai", "Sydney", "Hong Kong", "Rome"]' > $OUT/api/cities3d.json
CLOUDS=$(ls $OUT/tex | sed -n 's/^clouds-\([0-9]*\)\.png$/\1/p' | paste -sd, -)

# 2. The recording, exactly as the program plays it back (PLAY_FROM).
cd /tmp/plive
OPEN_BROWSER=false PLAY_FROM=/tmp/plive/rec.json ./northern-lights --no-browser --port 8796 > play.log 2>&1 &
PLAY=$!
for i in $(seq 1 60); do curl -sf http://127.0.0.1:8796/api/health >/dev/null && break; sleep 1; done
curl -sf http://127.0.0.1:8796/api/globe > $OUT/api/globe.json
curl -sf "http://127.0.0.1:8796/api/history?since=0" > $OUT/api/history.json || echo '{}' > $OUT/api/history.json
curl -sf http://127.0.0.1:8796/api/voice/status > $OUT/api/voice-status.json
curl -sf http://127.0.0.1:8796/api/ask/status > $OUT/api/ask-status.json
curl -sf http://127.0.0.1:8796/api/cameras > $OUT/api/cameras.json || echo '{"feeds":{},"cams":[]}' > $OUT/api/cameras.json
kill $PLAY || true
# The raw payloads the recording kept (each as the live app gave it), in one file.
python3 -c 'import json; r=json.load(open("/tmp/plive/rec.json")); json.dump(r.get("raw", {}), open("/tmp/preview/api/raw.json", "w"))'

# The preview has the pictures and tiles the live run saved, and the recorded data.
python3 - "$CLOUDS" <<'PY'
import json, os, sys
p = "/tmp/preview/api/globe.json"
d = json.load(open(p))
assert d["recorded_at"] > 0, "the preview shows a recording of the live feeds"
d["textures"] = sorted(f[:-4] for f in os.listdir("/tmp/preview/tex") if f.endswith(".jpg"))
d["clouds"] = [float(x) for x in sys.argv[1].split(",") if x]
d["city3d"] = True
json.dump(d, open(p, "w"))
print("preview:", len(d["events"]), "events,", len(d["planes"]), "planes, recorded at", d["recorded_at"], d["textures"], "pictures,", len(d["clouds"]), "clouds")
PY

# The bundle goes into a public log. The weather agencies put contact addresses in their
# messages: hidden here, in every data file of the bundle. Then checked, with the sightings.
python3 - <<'PY'
import glob, json, re
address = re.compile(r"[\w.%+-]+@[\w.-]+")
n = 0
def clean(v):
    global n
    if isinstance(v, str):
        v, k = address.subn("(address hidden)", v)
        n += k
        return v
    if isinstance(v, list): return [clean(x) for x in v]
    if isinstance(v, dict): return {k: clean(x) for k, x in v.items()}
    return v
for f in glob.glob("/tmp/preview/api/**/*.json", recursive=True):
    d = clean(json.load(open(f, encoding="utf-8")))
    json.dump(d, open(f, "w", encoding="utf-8"), ensure_ascii=False)
    assert not address.search(open(f, encoding="utf-8").read()), f + " holds an email address"
    if f.endswith("/globe.json"):
        assert not d["sightings"], "the preview holds wildlife sightings"
print("preview data:", n, "email addresses hidden, no wildlife sightings")
PY
cp -r $GITHUB_WORKSPACE/web/pkg $OUT/pkg
du -sh $OUT/* ; find $OUT/tiles -type f | wc -l
cd /tmp && tar czf preview.tgz preview && ls -la preview.tgz
echo "=====PREVIEW BEGIN"
base64 -w 120 preview.tgz
echo "=====PREVIEW END"

# 3. Put the static preview together and check it starts with no program behind it,
#    served from a sub-folder the way the preview host serves it.
python3 $GITHUB_WORKSPACE/tools/preview/build_site.py /tmp/preview $GITHUB_WORKSPACE/web /tmp/site/sub/preview "${GITHUB_SHA:0:7}"
(cd /tmp/site && python3 -m http.server 8899 > /dev/null 2>&1) &
SRV=$!
sleep 2
mkdir -p /tmp/pshots
google-chrome --headless=new --no-sandbox --use-angle=swiftshader --enable-unsafe-swiftshader \
  --window-size=1400,850 --virtual-time-budget=20000 --dump-dom "http://127.0.0.1:8899/sub/preview/index.html" > /tmp/pdom.html 2>/dev/null || true
if grep -q "COULD NOT START" /tmp/pdom.html; then grep -o "COULD NOT START[^<]*" /tmp/pdom.html; exit 1; fi
grep -o "RECORDED [0-9-]* [0-9:]* UTC[^<]*" /tmp/pdom.html || { echo "preview did not show when its data was recorded"; exit 1; }
# Every stylesheet the real page has is in the preview too, or its panels lose their backing.
for c in $(grep -o 'href="/[a-z]*\.css"' $GITHUB_WORKSPACE/web/index.html | tr -d '"' | sed 's|href=/||') panel.css; do
  grep -q "/$c\"" /tmp/pdom.html || { echo "the preview page does not load $c"; exit 1; }
done
if grep -q "SAMPLE" /tmp/pdom.html; then echo "the preview shows a SAMPLE mark"; grep -o ".\{60\}SAMPLE.\{60\}" /tmp/pdom.html | head; exit 1; fi
google-chrome --headless=new --no-sandbox --use-angle=swiftshader --enable-unsafe-swiftshader \
  --hide-scrollbars --window-size=1400,850 --virtual-time-budget=25000 \
  --screenshot=/tmp/pshots/preview1.png "http://127.0.0.1:8899/sub/preview/index.html" 2>/dev/null || true
# Close-ups in the static preview: saved cities must draw their tiles, and a
# place with nothing saved must still show ground (the whole-Earth picture).
(cd $GITHUB_WORKSPACE/tools/ci && npm init -y >/dev/null && npm i --silent puppeteer-core@23 >/dev/null 2>&1) || true
P=http://127.0.0.1:8899/sub/preview/index.html
node $GITHUB_WORKSPACE/tools/ci/shoot.mjs "$P#v=40.706,-74.011,8000.00,0,30.0,70.0" /tmp/pshots/preview-nyc.png 60 | tee /tmp/p-nyc.txt || true
node $GITHUB_WORKSPACE/tools/ci/shoot.mjs "$P#v=51.5074,-0.1278,8000.00,0,30.0,70.0" /tmp/pshots/preview-london.png 60 | tee /tmp/p-london.txt || true
node $GITHUB_WORKSPACE/tools/ci/shoot.mjs "$P#v=35.6812,139.7671,8000.00,0,200.0,65.0" /tmp/pshots/preview-tokyo.png 60 | tee /tmp/p-tokyo.txt || true
node $GITHUB_WORKSPACE/tools/ci/shoot.mjs "$P#v=-33.8688,151.2093,8000.00,0,30.0,70.0" /tmp/pshots/preview-sydney.png 45 | tee /tmp/p-sydney.txt || true
kill $SRV || true
for c in nyc london tokyo sydney; do
  grep -q "ready=true" /tmp/p-$c.txt || { echo "preview close-up $c didn't finish drawing"; exit 1; }
done
# Saved cities must show real streets and buildings, not one flat colour or blur.
for c in nyc london tokyo; do
  grep '^shot ' /tmp/p-$c.txt | awk -F'detail=' '{split($2,a,","); if (a[1]+0 < 3) exit 1}' || { echo "preview close-up $c shows no detail"; exit 1; }
done
for f in /tmp/pshots/*.png; do
  echo "=====SHOT $(basename "${f%.png}") BEGIN"; base64 -w0 "$f"; echo; echo "=====SHOT END"
done
echo "static preview starts and shows the recorded real data"
