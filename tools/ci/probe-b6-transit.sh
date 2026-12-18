#!/usr/bin/env bash
# Live check for round 6's transit vehicles: GTFS-realtime vehicle positions from
# Helsinki (HSL), Adelaide Metro, Calgary Transit and Halifax Transit, and the Dutch NDOV best-effort KV6 stream (CC0,
# ZeroMQ over TCP). Prints what each official address sends now, with a vehicle
# count and one sample. Exits non-zero only when a feed the app turns on by default
# answers 200 with something that is not a vehicle feed; time-outs, 429 and 5xx
# answers from the outside site are printed and skipped.
set -u
UA="northern-lights (+https://github.com/Yuno550/globe-dashboard)"
dir=$(mktemp -d)
fail=0

GTFS_PY='
import sys, struct, os, datetime, zoneinfo
raw = open(sys.argv[1], "rb").read()
def varint(b, i):
    v = s = 0
    while True:
        c = b[i]; i += 1
        v |= (c & 0x7f) << s; s += 7
        if c < 0x80: return v, i
def fields(b):
    i = 0
    while i < len(b):
        k, i = varint(b, i)
        f, w = k >> 3, k & 7
        if w == 0: v, i = varint(b, i)
        elif w == 1: v = b[i:i+8]; i += 8
        elif w == 5: v = b[i:i+4]; i += 4
        elif w == 2:
            n, i = varint(b, i); v = b[i:i+n]; i += n
        else: raise ValueError("wire type %d" % w)
        yield f, v
head = raw[:200].decode("utf-8", "replace").lstrip().lower()
print("first bytes:", raw[:48].hex(), repr(raw[:80]))
import re, base64
if raw[:1] != b"\x0a" and re.fullmatch(rb"[A-Za-z0-9+/=\s\"]+", raw[:4000]):
    raw = base64.b64decode(raw.strip().strip(b"\""))
    print("base64 text, decoded to", len(raw), "bytes")
if head.startswith("{"):
    print("JSON answer:", raw[:700].decode("utf-8", "replace"))
assert not head.startswith("<") and not head.startswith("{"), "a web page or JSON, not protobuf: " + head[:120]
assert len(raw) < 24 * 1024 * 1024, "over the app size cap"
ents = [v for f, v in fields(raw) if f == 2]
vps = [v for e in ents for f, v in fields(e) if f == 4]
print("entities:", len(ents), "vehicles:", len(vps), "bytes:", len(raw))
import time
for f, v in fields(raw):
    if f == 1:
        hts = [x for ff, x in fields(v) if ff == 3]
        print("header timestamp:", hts, "now:", int(time.time()), "version:", [x for ff, x in fields(v) if ff == 1])
ts = []
for vp in vps:
    ts += [v for f, v in fields(vp) if f == 5]
if ts:
    print("vehicle times: oldest", min(ts), "newest", max(ts), "now", int(time.time()))
for vp in vps[:2]:
    d = {}
    for f, v in fields(vp):
        if f == 1: d["trip"] = {ff: vv.decode("utf-8", "replace") for ff, vv in fields(v) if isinstance(vv, bytes) and ff in (1, 5)}
        if f == 2: d["pos"] = [round(struct.unpack("<f", vv)[0], 5) for ff, vv in fields(v) if ff in (1, 2, 3, 5)]
        if f == 5: d["t"] = v
        if f == 8: d["vehicle"] = {ff: vv.decode("utf-8", "replace") for ff, vv in fields(v) if isinstance(vv, bytes)}
    print("sample:", d)
tz = os.environ.get("NIGHT_TZ")
hour = datetime.datetime.now(zoneinfo.ZoneInfo(tz)).hour if tz else 12
if not vps:
    has_header = any(f == 1 for f, v in fields(raw))
    assert has_header and (hour < 5 or hour >= 23), "no vehicles at %02d h local time" % hour
    print("no vehicles at %02d h local time (%s): services stopped for the night" % (hour, tz))
'

probe() { # name tz url [extra curl args]
  local name=$1 tz=$2 url=$3
  shift 3
  local out="$dir/$name" code
  code=$(curl -sS -L --compressed -m 60 -A "$UA" -H "Accept: application/x-protobuf, application/octet-stream, */*" "$@" \
    -o "$out" -w '%{http_code} %{size_download} %{content_type}' "$url" 2>"$out.err")
  echo "===== $name $url -> $code $(head -c 200 "$out.err")"
  case "${code%% *}" in
    200)
      if NIGHT_TZ=$tz python3 -I -c "$GTFS_PY" "$out"; then echo "OK $name"; else echo "FAILED $name"; return 1; fi ;;
    000 | 429 | 5??) echo "SKIP $name: the outside site did not answer properly; not a failure"; return 0 ;;
    *) head -c 300 "$out"; echo; echo "FAILED $name"; return 1 ;;
  esac
}

echo "##### GTFS-realtime vehicle positions (default on)"
probe hsl Europe/Helsinki "https://realtime.hsl.fi/realtime/vehicle-positions/v2/hsl" || fail=1
probe adelaide Australia/Adelaide "https://gtfs.adelaidemetro.com.au/v1/realtime/vehicle_positions" || fail=1
probe calgary America/Edmonton "https://data.calgary.ca/download/am7c-qe3u/application%2Foctet-stream" || fail=1
probe halifax America/Halifax "https://gtfs.halifax.ca/realtime/Vehicle/VehiclePositions.pb" || fail=1

echo "##### For the record only (not used by the app)"
probe adelaide-v2 Australia/Adelaide "https://gtfs.adelaidemetro.com.au/v2/realtime/vehicle_positions" || true
probe adelaide-pb Australia/Adelaide "https://gtfs.adelaidemetro.com.au/v1/realtime/vehicle_positions?format=protobuf" || true
probe waterloo America/Toronto "https://webapps.regionofwaterloo.ca/api/grt-routes/api/vehiclepositions" || true
probe edmonton America/Edmonton "https://gtfs.edmonton.ca/TMGTFSRealTimeWebService/Vehicle/VehiclePositions.pb" || true

echo "##### Calgary: do the vehicles with early-2025 times move? (two reads 35 s apart)"
python3 -I - <<'PY' || true
import struct, time, urllib.request
URL = "https://data.calgary.ca/download/am7c-qe3u/application%2Foctet-stream"
def varint(b, i):
    v = s = 0
    while True:
        c = b[i]; i += 1
        v |= (c & 0x7f) << s; s += 7
        if c < 0x80: return v, i
def fields(b):
    i = 0
    while i < len(b):
        k, i = varint(b, i)
        f, w = k >> 3, k & 7
        if w == 0: v, i = varint(b, i)
        elif w == 1: v = b[i:i+8]; i += 8
        elif w == 5: v = b[i:i+4]; i += 4
        elif w == 2:
            n, i = varint(b, i); v = b[i:i+n]; i += n
        else: raise ValueError(w)
        yield f, v
def read():
    req = urllib.request.Request(URL, headers={"User-Agent": "northern-lights (+https://github.com/Yuno550/globe-dashboard)"})
    raw = urllib.request.urlopen(req, timeout=60).read()
    out = {}
    for f, e in fields(raw):
        if f != 2: continue
        for ff, vp in fields(e):
            if ff != 4: continue
            d = {"t": 0}
            for g, v in fields(vp):
                if g == 2: d["pos"] = tuple(round(struct.unpack("<f", x)[0], 5) for h, x in fields(v) if h in (1, 2))
                if g == 5: d["t"] = v
                if g == 8: d["id"] = [x.decode("utf-8", "replace") for h, x in fields(v) if h == 1][:1]
            if d.get("id") and d.get("pos"): out[d["id"][0]] = d
    return out
try:
    a = read(); time.sleep(35); b = read()
except Exception as e:
    print("SKIP calgary twice:", e); raise SystemExit(0)
now = time.time()
for name, pick in (("stale time", lambda d: now - d["t"] > 900), ("fresh time", lambda d: now - d["t"] <= 900)):
    ids = [k for k in a if k in b and pick(b[k])]
    moved = sum(1 for k in ids if a[k]["pos"] != b[k]["pos"])
    print(f"calgary {name}: {len(ids)} vehicles in both reads, {moved} moved")
PY

echo "##### Licence pages (printed for the checker)"
python3 -I - <<'PY' || true
import html, re, urllib.request
for url in ["https://data.calgary.ca/stories/s/Open-Calgary-Terms-of-Use/u45n-7awa",
            "https://data-hrm.hub.arcgis.com/pages/open-data-licence"]:
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "northern-lights (+https://github.com/Yuno550/globe-dashboard)"})
        t = urllib.request.urlopen(req, timeout=60).read().decode("utf-8", "replace")
    except Exception as e:
        print("SKIP", url, e); continue
    t = html.unescape(re.sub(r"\\u003c", "<", re.sub(r"\\u003e", ">", t)))
    t = re.sub(r"\s+", " ", re.sub(r"<[^>]+>", " ", t))
    print("=====", url, len(t), "characters")
    shown = 0
    for k in ["Open Government Licence", "commercial", "Attribution", "Contains information", "free to", "lawful purpose"]:
        for m in list(re.finditer(re.escape(k), t, re.I))[:2]:
            print(" ..", t[max(0, m.start() - 200):m.start() + 300]); shown += 1
    if not shown: print(" no licence words found; first 600:", t[:600])
PY

echo "##### NDOV best-effort KV6 stream (CC0, ZeroMQ over TCP), 25 s"
python3 -I - <<'PY' || fail=1
import socket, struct, zlib, time, re, sys
HOST, PORT = "pubsub.besteffort.ndovloket.nl", 7658
TOPICS = ["/ARR/KV6posinfo", "/CXX/KV6posinfo", "/IVU/KV6posinfo", "/EBS/KV6posinfo", "/GVB/KV6posinfo",
          "/OPENOV/KV6posinfo", "/QBUZZ/KV6posinfo", "/RIG/KV6posinfo", "/KEOLIS/KV6posinfo"]
try:
    s = socket.create_connection((HOST, PORT), timeout=15)
except OSError as e:
    print("SKIP ndov: no connection:", e); sys.exit(0)
s.settimeout(15)
buf = b""
def need(n):
    global buf
    while len(buf) < n:
        c = s.recv(65536)
        if not c: raise EOFError("closed")
        buf += c
    out, buf = buf[:n], buf[n:]
    return out
greet = b"\xff" + b"\0" * 8 + b"\x7f" + b"\x03\x00" + b"NULL".ljust(20, b"\0") + b"\x00" + b"\0" * 31
s.sendall(greet)
try:
    g = need(64)
except (EOFError, OSError) as e:
    print("SKIP ndov: no greeting:", e); sys.exit(0)
print("greeting:", g[:12].hex(), "mechanism:", g[12:32].rstrip(b"\0"))
def frame(flags, body):
    return (bytes([flags, len(body)]) if len(body) < 256 else bytes([flags | 2]) + struct.pack(">Q", len(body))) + body
ready = b"\x05READY" + b"\x0bSocket-Type" + struct.pack(">I", 3) + b"SUB"
s.sendall(frame(4, ready))
for t in TOPICS:
    s.sendall(frame(0, b"\x01" + t.encode()))
def read_frame():
    fl = need(1)[0]
    n = struct.unpack(">Q", need(8))[0] if fl & 2 else need(1)[0]
    return fl, need(n)
end = time.time() + 25
msgs, pos, topics, sample = 0, 0, {}, None
try:
    while time.time() < end:
        fl, body = read_frame()
        if fl & 4:
            print("command:", body[:40]); continue
        parts = [body]
        while fl & 1:
            fl, body = read_frame(); parts.append(body)
        msgs += 1
        topic = parts[0].decode("utf-8", "replace")
        topics[topic] = topics.get(topic, 0) + 1
        if len(parts) > 1:
            try:
                xml = zlib.decompress(parts[1], 47).decode("utf-8", "replace")
            except Exception as e:
                xml = ""; print("not gzip:", e, parts[1][:40])
            n = len(re.findall(r"<rd-x>", xml))
            pos += n
            if n and sample is None:
                m = re.search(r"<(ONROUTE|ONSTOP|DEPARTURE|ARRIVAL)>.*?</\1>", xml, re.S)
                sample = m.group(0) if m else xml[:600]
except (socket.timeout, EOFError, OSError) as e:
    print("stream stopped:", e)
print("messages:", msgs, "position blocks:", pos)
print("topics:", topics)
print("sample:", (sample or "")[:900])
if msgs == 0:
    print("SKIP ndov: nothing heard (not counted as a failure)")
PY

echo "probe-b6-transit: done, fail=$fail"
exit $fail
