#!/usr/bin/env python3
"""CI helper (not shipped): reads a recording of the live feeds (RECORD_TO).

usage: recording_summary.py <recording.json>                 prints what is in it
       recording_summary.py <recording.json> --plane-link    prints a page link that tracks a real
                                                             plane near home, or nothing if it has none
"""
import json
import math
import sys
import time

r = json.load(open(sys.argv[1], encoding="utf-8"))
d = r["data"]


def km(h, p):
    a = math.radians(p["lat"] - h["lat"])
    b = math.radians(p["lon"] - h["lon"])
    return math.hypot(a, b * math.cos(math.radians(h["lat"]))) * 6371


if "--plane-link" in sys.argv:
    ps = sorted([p for p in d.get("planes", []) if p.get("speed_ms", 0) > 50], key=lambda p: km(d["home"], p))
    if ps:
        p = ps[0]
        print(f'#v={p["lat"]:.3f},{p["lon"]:.3f},7.00,0,30.0,50.0&track=plane:{p["id"]}&inspect=plane:{p["id"]}')
    sys.exit(0)

assert r.get("format") == "globe-dashboard-recording", "not a recording"
assert r.get("recorded_at", 0) > 0, "the recording has no time"
when = time.strftime("%Y-%m-%d %H:%M:%S UTC", time.gmtime(r["recorded_at"] / 1000))
ok = sorted(k for k, s in d["sources"].items() if s["status"] == "ok")
down = sorted(k for k, s in d["sources"].items() if s["status"] in ("error", "stale"))
print("recorded at:", when)
print("pins:", len(d["events"]), "planes:", len(d["planes"]), "ships:", len(d["ships"]), "sats:", len(d["sats"]),
      "side rows:", len(d["side"]), "cameras:", len(r.get("cameras", {}).get("cams", [])), "raw payloads:", len(r.get("raw", {})))
print("feeds ok:", len(ok), ok)
print("feeds down:", down)
kinds = {}
for e in d["events"]:
    kinds[e["kind"]] = kinds.get(e["kind"], 0) + 1
print("pins by kind:", kinds)
# A recording holds only what the feeds sent: every pin names the source it came from.
assert all(e.get("source") for e in d["events"]), "a pin without a source"
assert all("sample" not in e for e in d["events"] + d["side"]), "a made-up item"
# Vehicles by system, with the most common route id shapes (letters kept, digits as #),
# so the close-up's model picks can be checked against what each feed really sends.
import re
from collections import Counter
systems = {}
for v in d.get("vehicles", []):
    systems.setdefault(v.get("system", "?"), []).append(v)
for s, vs in sorted(systems.items()):
    shapes = Counter(re.sub(r"\d+", "#", v.get("route", ""))[:24] for v in vs)
    labels = Counter(re.sub(r"\d+", "#", v.get("label", ""))[:32] for v in vs)
    print(f"vehicles {s}: {len(vs)}; routes {shapes.most_common(25)}; labels {labels.most_common(8)}")
