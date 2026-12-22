#!/usr/bin/env bash
# Live check of the world alert and air feeds: Canada (ECCC), typhoons (JTWC),
# tsunami messages (NOAA tsunami.gov) and air quality (Open-Meteo, CAMS).
# Prints status, size and the start of each answer, checks each looks like the
# data the parsers expect, and exits non-zero if any feed is down or changed shape.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
dir=$(mktemp -d)
fail=0

skipped=0

get() { # name url
  local out="$dir/$1"
  local info
  info=$(curl -sS -L -m 60 -A "$UA" -o "$out" -w '%{http_code} %{size_download} %{content_type}' "$2" 2>&1)
  # A server that is out (no answer, 429 or 5xx) is asked once more, then skipped.
  if out_now "$info"; then
    echo "===== $1 out ($(printf '%s' "$info" | tr '\n' ' ')), asking again in 15 s" >&2
    sleep ${OUT_SLEEP:-15}
    info=$(curl -sS -L -m 90 -A "$UA" -o "$out" -w '%{http_code} %{size_download} %{content_type}' "$2" 2>&1)
    if out_now "$info"; then touch "$out.silent"; fi
  fi
  echo "===== $1 $info" >&2
  echo "$out"
}

check() { # name file python-check
  local name=$1 file=$2
  # A feed that didn't answer twice is a skip, not a change of shape; more than one fails.
  if [ -e "$file.silent" ]; then
    echo "SKIP $name: the server was out twice (no answer, 429 or 5xx)"
    skipped=$((skipped + 1))
    return
  fi
  if python3 -I - "$file" <<PY
import json, sys
raw = open(sys.argv[1], 'rb').read()
text = raw.decode('utf-8', 'replace')
print(text[:1500])
$3
PY
  then echo "OK $name"; else echo "FAILED $name"; fail=1; fi
}

f=$(get eccc "https://api.weather.gc.ca/collections/weather-alerts/items?f=json&lang=en&limit=1000")
check eccc "$f" '
v = json.loads(raw)
feats = v["features"]
print("features:", len(feats), "bytes:", len(raw))
if feats:
    p = feats[0]["properties"]
    print("keys:", sorted(p))
    print("geometry:", feats[0]["geometry"]["type"])
    for k in ("alert_type", "alert_name_en", "risk_colour_en", "status_en", "feature_name_en", "province", "publication_datetime", "event_end_datetime"):
        assert k in p, k
    print("types:", sorted({f["properties"].get("alert_type") for f in feats}))
    print("colours:", sorted({str(f["properties"].get("risk_colour_en")) for f in feats}))
    print("status:", sorted({str(f["properties"].get("status_en")) for f in feats}))
assert len(raw) < 24 * 1024 * 1024, "over the app size cap"
'

f=$(get jtwc "https://www.metoc.navy.mil/jtwc/rss/jtwc.rss")
check jtwc "$f" '
assert "<rss" in text or "<channel" in text, "not RSS"
import re
every = sorted(set(re.findall(r"https://www\.metoc\.navy\.mil/jtwc/products/[a-z]{2}[0-9]{4}web\.txt", text)))
# Numbers 90-99 are invests: formation alert (TCFA) texts with no warning position.
# The app skips them too (crates/server/src/sources/jtwc.rs warning_links).
invest = [l for l in every if re.search(r"/[a-z]{2}9[0-9]{3}web\.txt$", l)]
links = [l for l in every if l not in invest]
print("warning texts:", links)
if invest:
    print("SKIP jtwc invest/formation texts (no warning position to check):", invest)
open(sys.argv[1] + ".links", "w").write("\n".join(links))
'
if [ -s "$f.links" ]; then
  first=$(head -1 "$f.links")
  w=$(get jtwc-warning "$first")
  check jtwc-warning "$w" '
assert "WARNING POSITION" in text and "SUBJ/" in text, "warning text changed shape"
'
fi

for c in PHEB PAAQ; do
  f=$(get "tsunami-$c" "https://www.tsunami.gov/events/xml/${c}Atom.xml")
  check "tsunami-$c" "$f" '
assert "<feed" in text, "not Atom"
assert "geo:lat" in text and "geo:long" in text, "no position"
import re
print("links:", re.findall(r"<link[^>]*>", text)[:6])
'
done

f=$(get air "https://air-quality-api.open-meteo.com/v1/air-quality?latitude=40.71,28.61&longitude=-74.01,77.21&current=us_aqi,pm2_5,pm10")
check air "$f" '
v = json.loads(raw)
assert isinstance(v, list) and len(v) == 2, "expected one answer per city"
for r in v:
    print(r["current"])
    assert "us_aqi" in r["current"]
'

rm -rf "$dir"
if [ "$skipped" -gt 1 ]; then echo "FAILED: $skipped feeds did not answer"; fail=1; fi
exit $fail
