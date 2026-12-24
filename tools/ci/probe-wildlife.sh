#!/usr/bin/env bash
# Live check of iNaturalist's API: how many recent animal sightings name an open license, how many
# are non-commercial (left out), and what one record looks like. iNaturalist asks for about one
# request a second at most, so this waits 2 seconds between a handful of requests.
# This log is public: the names of the people who made the sightings are never printed.
set -u
. "$(dirname "$0")/outside.sh"
UA="northern-lights/0.3 (personal dashboard)"
API="https://api.inaturalist.org/v2/observations"
dir=$(mktemp -d)
bad=0
since=$(date -u -d '7 days ago' +%F)
base="d1=$since&quality_grade=research&captive=false&geo=true&iconic_taxa=Aves,Amphibia,Reptilia,Mammalia,Actinopterygii,Mollusca,Arachnida,Insecta,Animalia&without_taxon_id=43584"

count() { # label extra
  sleep 2
  out_get "$dir/n" "$1" -m 40 -A "$UA" "$API?$base&$2&per_page=0" || return
  python3 -I -c "import json,sys;print('   ', sys.argv[2], json.load(open(sys.argv[1])).get('total_results'))" "$dir/n" "$1" || bad=1
}
count "all licenses" "verifiable=true"
count "open (CC0, CC BY, CC BY-SA)" "license=cc0,cc-by,cc-by-sa"
count "non-commercial or no-derivatives" "license=cc-by-nc,cc-by-nc-sa,cc-by-nc-nd,cc-by-nd"
count "open, location open" "license=cc0,cc-by,cc-by-sa&geoprivacy=open&taxon_geoprivacy=open"

sleep 2
F="(id:!t,uri:!t,observed_on:!t,license_code:!t,geojson:!t,obscured:!t,geoprivacy:!t,taxon_geoprivacy:!t,public_positional_accuracy:!t,quality_grade:!t,captive:!t,place_guess:!t,taxon:(id:!t,name:!t,preferred_common_name:!t,iconic_taxon_name:!t,rank:!t),user:(login:!t,name:!t))"
if out_get "$dir/page" "one page of 200" -g -m 60 -D "$dir/head" -A "$UA" "$API?$base&license=cc0,cc-by,cc-by-sa&order_by=created_at&order=desc&per_page=200&fields=$F"; then
  grep -iE '^(cache-control|x-ratelimit|retry-after)' "$dir/head" || true
  python3 -I - "$dir/page" <<'PY' || bad=1
import collections, json, sys
d = json.load(open(sys.argv[1]))
r = d["results"]
print("  total:", d.get("total_results"), "in this page:", len(r))
print("  licenses:", dict(collections.Counter(o.get("license_code") for o in r)))
print("  obscured:", sum(bool(o.get("obscured")) for o in r), "geoprivacy:", dict(collections.Counter((o.get("geoprivacy"), o.get("taxon_geoprivacy")) for o in r)))
print("  groups:", dict(collections.Counter((o.get("taxon") or {}).get("iconic_taxon_name") for o in r)))
print("  observers:", len({(o.get("user") or {}).get("login") for o in r}), "days:", sorted({o.get("observed_on") or "" for o in r}))
hidden = next((o for o in r if o.get("obscured")), None)
for o in r[:3] + ([hidden] if hidden else []):
    o = json.loads(json.dumps(o))
    for k in list((o.get("user") or {})):
        if k in ("login", "name"):
            o["user"][k] = "(hidden)" if o["user"][k] else o["user"][k]
    print("  record:", json.dumps(o, ensure_ascii=False))
assert r, "no sightings"
assert all(o.get("license_code") in ("cc0", "cc-by", "cc-by-sa") for o in r), "a license that was not asked for"
PY
fi

# The rules this app follows, in iNaturalist's own words.
for p in "https://www.inaturalist.org/pages/api+recommended+practices" "https://www.inaturalist.org/pages/developers" "https://www.inaturalist.org/pages/terms"; do
  sleep 2
  out_get "$dir/terms" "$p" -L -m 40 -A "$UA" "$p" || continue
  python3 -I - "$dir/terms" <<'PY' || true
import html, re, sys
t = open(sys.argv[1], encoding="utf-8", errors="replace").read()
t = re.sub(r"(?s)<(script|style).*?</\1>", " ", t)
t = html.unescape(re.sub(r"<[^>]+>", " ", t))
t = re.sub(r"[\w.+-]+@[\w.-]+", "(address hidden)", re.sub(r"\s+", " ", t))
for s in re.split(r"(?<=[.!?])\s", t):
    if re.search(r"per second|per minute|API requests|scraping|User Agent|you agree to license|CC BY|media per|throttle|obscur|caching|artificial", s, re.I):
        print("   >", s.strip()[:420])
PY
done
out_verdict wildlife || bad=1
exit $bad
