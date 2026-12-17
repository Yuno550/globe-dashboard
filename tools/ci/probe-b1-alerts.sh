#!/usr/bin/env bash
# Live check of the European weather warning feeds (round 5): MET Norway, SMHI,
# FMI, DWD, GeoSphere Austria and AEMET.
# Prints status, size and the start of each answer, checks each looks like the
# data the parsers expect, and exits non-zero if any feed is down or changed shape.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
dir=$(mktemp -d)
fail=0

skipped=0

get() { # name url
  local out="$dir/$1" info code try
  for try in 1 2; do
    rm -f "$out"
    info=$(curl -sS -L -m $((try == 1 ? 60 : 90)) -A "$UA" -o "$out" -w '%{http_code} %{size_download} %{content_type}' "$2" 2>"$out.err")
    code=${info%% *}
    # No answer (time-out, no connection), too many requests or a server error is the outside
    # site being slow or down, not a change of shape: ask once more, then skip it.
    case "$code" in
      000 | 429 | 5??)
        if [ "$try" = 1 ]; then
          echo "===== $1 outside site did not answer ($info $(head -c 200 "$out.err")), asking again in 15 s" >&2
          sleep 15
          continue
        fi
        touch "$out.silent"
        ;;
    esac
    break
  done
  echo "===== $1 $info $(head -c 200 "$out.err")" >&2
  echo "$out"
}

check() { # name file python-check
  local name=$1 file=$2
  # A feed whose site didn't answer twice is a skip, not a change of shape.
  if [ -e "$file.silent" ]; then
    echo "SKIP $name: the outside site did not answer twice (slow or down); not a failure"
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
f=$(get met-norway "https://api.met.no/weatherapi/metalerts/2.0/current.json?lang=en")
check met-norway "$f" '
v = json.loads(raw)
feats = v["features"]
print("features:", len(feats))
for ft in feats[:3]:
    p = ft["properties"]
    print({k: p.get(k) for k in ("area", "awareness_level", "eventAwarenessName", "status", "type")}, ft["geometry"]["type"], ft.get("when"))
    assert "awareness_level" in p and "area" in p
'

f=$(get smhi "https://opendata-download-warnings.smhi.se/ibww/api/version/1/warning.json")
check smhi "$f" '
v = json.loads(raw)
assert isinstance(v, list), "not a list"
print("warnings:", len(v))
for w in v[:3]:
    for a in w["warningAreas"][:2]:
        print(w["event"].get("en"), a["warningLevel"]["code"], a["area"]["geometry"]["type"], a.get("approximateEnd"))
'

f=$(get fmi "https://alerts.fmi.fi/cap/feed/atom_en-GB.xml")
check fmi "$f" '
assert "<feed" in text, "not Atom"
import re
print("alerts inline:", text.count("<alert"), "escaped:", text.count("&lt;alert"), "polygons:", text.count("<polygon>"))
print("severities:", sorted(set(re.findall(r"<severity>([^<]*)</severity>", text))))
print("colors:", sorted(set(re.findall(r"<valueName>color</valueName>\s*<value>([^<]*)</value>", text))))
'

# DWD: the LATEST file if it exists, else the newest English status zip in the folder.
dwd="https://opendata.dwd.de/weather/alerts/cap/DISTRICT_DWD_STAT/"
f=$(get dwd-latest "${dwd}Z_CAP_C_EDZW_LATEST_PVW_STATUS_PREMIUMDWD_DISTRICT_EN.zip")
if ! python3 -I -c 'import sys,zipfile; zipfile.ZipFile(sys.argv[1])' "$f" 2>/dev/null; then
  echo "DWD LATEST file is not a zip; reading the folder"
  l=$(get dwd-list "$dwd")
  name=$(grep -o 'Z_CAP_C_EDZW_2[0-9]*_PVW_STATUS_PREMIUMDWD_DISTRICT_EN\.zip' "$l" | sort | tail -1)
  echo "newest: $name"
  if [ -e "$l.silent" ]; then f=$l; else f=$(get dwd-zip "$dwd$name"); fi
fi
check dwd "$f" '
import io, re, zipfile
z = zipfile.ZipFile(io.BytesIO(raw))
names = [n for n in z.namelist() if n.lower().endswith(".xml")]
print("files:", len(names), "unpacked bytes:", sum(z.getinfo(n).file_size for n in names))
assert names, "no CAP files"
x = z.read(names[0]).decode("utf-8", "replace")
print(x[:2500])
allx = "".join(z.read(n).decode("utf-8", "replace") for n in names[:400])
print("polygons:", allx.count("<polygon>"), "languages:", sorted(set(re.findall(r"<language>([^<]*)</language>", allx))))
print("severities:", sorted(set(re.findall(r"<severity>([^<]*)</severity>", allx))), "status:", sorted(set(re.findall(r"<status>([^<]*)</status>", allx))))
'

f=$(get geosphere "https://warnungen.zamg.at/wsapp/api/getWarnstatus")
check geosphere "$f" '
v = json.loads(raw)
feats = v["features"]
print("warnings:", len(feats))
for ft in feats[:3]:
    p = ft["properties"]
    print({k: p.get(k) for k in ("warnid", "wtype", "wlevel", "start", "end")}, "municipalities:", len(p.get("gemeinden", [])), ft["geometry"]["type"])
'

f=$(get aemet-rss "https://www.aemet.es/documentos_d/eltiempo/prediccion/avisos/rss/CAP_AFAE_RSS.xml")
check aemet-rss "$f" '
import re
links = [l for l in re.findall(r"<link>([^<]*)</link>", text) if l.endswith(".tar.gz")]
print("archives:", links[:2])
assert links, "no archive link"
open(sys.argv[1] + ".tgz", "w").write(links[0])
'
if [ -s "$f.tgz" ]; then
  t=$(get aemet-tgz "$(cat "$f.tgz")")
  check aemet-tgz "$t" '
import io, re, tarfile
tf = tarfile.open(fileobj=io.BytesIO(raw))
names = [m.name for m in tf.getmembers() if m.isfile()]
print("files:", len(names), names[:3])
xs = [tf.extractfile(n).read().decode("utf-8", "replace") for n in names[:300]]
if xs:
    print(xs[0][:2500])
allx = "".join(xs)
print("polygons:", allx.count("<polygon>"), "languages:", sorted(set(re.findall(r"<language>([^<]*)</language>", allx))))
print("params:", sorted(set(re.findall(r"<valueName>([^<]*)</valueName>", allx)))[:20])
'
fi

rm -rf "$dir"
# Outside sites that were slow or down are reported, never failed: the job must not be flaky.
if [ "$skipped" -gt 0 ]; then echo "NOTE: $skipped feed(s) skipped because the outside site did not answer"; fi
exit $fail
