#!/usr/bin/env bash
# Live check for round 5's lightning feeds (FMI and DMI, on by default) and the
# raw-TCP streams that keep two feeds opt-in (Kystverket AIS, NDOV/GOVI CC0
# realtime). Prints what each official address sends now; exits non-zero only
# when a feed the app turns on by default sends nothing usable.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
fail=0
mkdir -p /tmp/b4
end=$(date -u +%Y-%m-%dT%H:%M:%SZ)
start=$(date -u -d '-15 min' +%Y-%m-%dT%H:%M:%SZ)

get() { # name url; returns 0 on 200, 2 when the outside site is slow or down, 1 otherwise
  local name=$1 url=$2 code
  code=$(curl -sS -L --compressed -m 60 -A "$UA" -o "/tmp/b4/$name" -w '%{http_code} %{size_download} %{content_type}' "$url" 2>"/tmp/b4/$name.err")
  echo "=====$name $code $(head -c 200 "/tmp/b4/$name.err")"
  case "${code%% *}" in
    200) return 0 ;;
    # No answer (time-out, no connection), too many requests or a server error: the outside
    # site is slow or down, which is reported but doesn't fail the job.
    000 | 429 | 5??) echo "SKIP $name: the outside site did not answer properly; not a failure"; return 2 ;;
    *) return 1 ;;
  esac
}

echo "##### Lightning, FMI open data WFS (default on), $start to $end"
get fmi "https://opendata.fmi.fi/wfs?service=WFS&version=2.0.0&request=getFeature&storedquery_id=fmi::observations::lightning::simple&parameters=peak_current&starttime=$start&endtime=$end"
r=$?
if [ "$r" = 0 ]; then
  if grep -q "FeatureCollection" /tmp/b4/fmi; then
    grep -o 'numberReturned="[0-9]*"' /tmp/b4/fmi | head -1
    grep -o '<gml:pos>[^<]*</gml:pos>' /tmp/b4/fmi | head -2
  else
    echo "not a WFS answer:"; head -c 400 /tmp/b4/fmi; echo; fail=1
  fi
elif [ "$r" = 1 ]; then
  head -c 400 /tmp/b4/fmi; echo; fail=1
fi
# The same query for a summer hour, to show the answer's shape with flashes in it.
get fmi-summer "https://opendata.fmi.fi/wfs?service=WFS&version=2.0.0&request=getFeature&storedquery_id=fmi::observations::lightning::simple&parameters=peak_current&starttime=2026-08-05T12:00:00Z&endtime=2026-08-05T12:15:00Z" \
  && { grep -o 'numberReturned="[0-9]*"' /tmp/b4/fmi-summer | head -1; grep -o '<wfs:member>' /tmp/b4/fmi-summer | wc -l; tr -d '\n' < /tmp/b4/fmi-summer | grep -o '<wfs:member>.*</wfs:member>' | head -c 700; echo; }

echo "##### Lightning, DMI Lightning Data API (default on), $start to $end"
get dmi "https://opendataapi.dmi.dk/v2/lightningdata/collections/observation/items?datetime=$start/$end&limit=20000"
r=$?
if [ "$r" = 0 ]; then
  python3 -c "import json;v=json.load(open('/tmp/b4/dmi'));f=v['features'];print(len(f),'flashes, numberReturned',v.get('numberReturned'));print(json.dumps(f[:1]))" || fail=1
elif [ "$r" = 1 ]; then
  head -c 400 /tmp/b4/dmi; echo; fail=1
fi

echo "##### Ships off Norway, Kystverket open AIS (opt-in, raw TCP)"
ais=$(timeout 20 bash -c 'exec 3<>/dev/tcp/153.44.253.27/5631 && head -c 600 <&3' 2>&1)
if [ -n "$ais" ]; then echo "$ais" | head -5; else echo "no answer from 153.44.253.27:5631 in 20 s"; fi

echo "##### NDOV best-effort BISON stream (CC0, ZeroMQ over raw TCP; not used by the app yet)"
# A ZeroMQ peer sends its greeting first: ff 00 00 00 00 00 00 00 01 7f, then the version.
zmq=$(timeout 20 bash -c 'exec 3<>/dev/tcp/pubsub.besteffort.ndovloket.nl/7658 && head -c 10 <&3 | od -An -tx1' 2>&1)
if [ -n "$zmq" ]; then echo "greeting: $zmq"; else echo "no answer from pubsub.besteffort.ndovloket.nl:7658 in 20 s"; fi

echo "##### done (fail=$fail)"
exit $fail
