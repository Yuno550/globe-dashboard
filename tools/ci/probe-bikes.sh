#!/usr/bin/env bash
# Live check of the bike share feeds the app reads (crates/server/src/sources/bikes.rs):
# each system's own system_information must still name the open license it is listed
# for, and its station list and counts must join. Prints the license line as sent.
# A system whose server is out (no answer, 429 or 5xx, twice) is a SKIP; see outside.sh.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
dir=$(mktemp -d)
fail=0
while IFS='|' read -r key base states; do
  [ -z "$key" ] && continue
  out_checked
  silent=""
  for part in system_information station_information station_status; do
    for try in 1 2; do
      info=$(curl -sS -L --compressed -m 60 -A "$UA" -o "$dir/$key-$part" -w '%{http_code} %{size_download} %{content_type}' "$base/$part.json" 2>&1)
      out_now "$info" || break
      [ "$try" = 1 ] && sleep "${OUT_SLEEP:-15}"
    done
    echo "===== $key $part $info"
    out_now "$info" && silent="$info"
  done
  if [ -n "$silent" ]; then out_skip "$key" "$silent"; continue; fi
  if python3 -I - "$dir/$key" "$states" <<'PY'
import json, sys
info, places, status = (json.load(open(f"{sys.argv[1]}-{p}")) for p in ("system_information", "station_information", "station_status"))
lic = {k: info["data"].get(k) for k in ("license_id", "license_url") if info["data"].get(k)}
print("license as sent:", json.dumps(lic))
assert sys.argv[2] in lic.values(), "the feed no longer names " + sys.argv[2]
at = {x["station_id"] for x in places["data"]["stations"]}
now = [x for x in status["data"]["stations"] if x["station_id"] in at]
bikes = sum(x.get("num_bikes_available", x.get("num_vehicles_available")) or 0 for x in now)
print("stations:", len(at), "with counts:", len(now), "bikes:", bikes, "updated:", status["last_updated"])
assert now, "no station has a count"
PY
  then echo "OK $key"; else echo "FAILED $key"; fail=1; fi
done <<'LIST'
yvr|https://gbfs.kappa.fifteen.eu/gbfs/3.0/mobi/en|https://spdx.org/licenses/ODbL-1.0.html
mrs|https://gbfs.omega.fifteen.eu/gbfs/3.0/marseille/en|https://spdx.org/licenses/ODbL-1.0.html
tyo|https://api-public.odpt.org/api/v4/gbfs/docomo-cycle-tokyo|https://creativecommons.org/licenses/by/4.0/deed.ja
vie|https://gbfs.nextbike.net/maps/gbfs/v2/nextbike_wr/de|CC0-1.0
zag|https://gbfs.nextbike.net/maps/gbfs/v2/nextbike_hd/hr|CC0-1.0
got|https://gbfs.nextbike.net/maps/gbfs/v2/nextbike_zg/sv|CC0-1.0
bcn|https://gbfs.nextbike.net/maps/gbfs/v2/nextbike_bs/ca|CC0-1.0
dub|https://api.cyclocity.fr/contracts/dublin/gbfs/v3|https://developer.jcdecaux.com/files/Open-Licence-fr.pdf
lys|https://api.cyclocity.fr/contracts/lyon/gbfs/v3|https://developer.jcdecaux.com/files/Open-Licence-fr.pdf
LIST

out_verdict probe-bikes || fail=1
echo "probe-bikes: done, fail=$fail"
exit $fail
