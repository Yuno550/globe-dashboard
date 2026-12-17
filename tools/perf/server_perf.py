#!/usr/bin/env python3
"""CI helper (not shipped): runs the program for a few minutes and measures it.

usage: server_perf.py --exe <program> --name <run name> --out <folder>
                      [--minutes 5] [--port 8795] [--play rec.json] [--record rec.json]
                      [--env KEY=VALUE ...] [--workdir <folder>]

Copies the program into a fresh folder (so its data folder starts empty, the
way a first run does), starts it, asks for /api/globe every 30 seconds the way
an open page does, and samples memory, CPU time, threads and handles every
2 seconds. At the end it times /api/globe and /api/health ten times each,
measures the data folder on disk, and writes <out>/server-<name>.json.

Exits non-zero only if the program crashed or never started; the numbers
themselves never fail the run.
"""
import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import procstat  # noqa: E402

ap = argparse.ArgumentParser()
ap.add_argument("--exe", required=True)
ap.add_argument("--name", required=True)
ap.add_argument("--out", required=True)
ap.add_argument("--minutes", type=float, default=5)
ap.add_argument("--port", type=int, default=8795)
ap.add_argument("--play")
ap.add_argument("--record")
ap.add_argument("--workdir")
ap.add_argument("--env", action="append", default=[])
ap.add_argument("--keep", action="store_true", help="leave the program running and print its pid")
a = ap.parse_args()

base = f"http://127.0.0.1:{a.port}"
work = os.path.abspath(a.workdir or os.path.join(a.out, f"run-{a.name}"))
os.makedirs(a.out, exist_ok=True)
shutil.rmtree(work, ignore_errors=True)
os.makedirs(work)
exe = os.path.join(work, os.path.basename(a.exe))
shutil.copy2(a.exe, exe)
# The full build's speech helper sits next to the program.
for extra in ("northern-lights-whisper", "northern-lights-whisper.exe"):
    src = os.path.join(os.path.dirname(os.path.abspath(a.exe)), extra)
    if os.path.exists(src):
        shutil.copy2(src, work)
env = dict(os.environ, OPEN_BROWSER="false", AUTO_UPDATE="false")
for kv in a.env:
    k, _, v = kv.partition("=")
    env[k] = v
if a.play:
    env["PLAY_FROM"] = os.path.abspath(a.play)
if a.record:
    env["RECORD_TO"] = os.path.abspath(a.record)
    env.setdefault("RECORD_AFTER", "60")


def get(path, timeout=60):
    t = time.perf_counter()
    with urllib.request.urlopen(base + path, timeout=timeout) as r:
        body = r.read()
    return body, (time.perf_counter() - t) * 1000


log = open(os.path.join(work, "server.log"), "wb")
t0 = time.time()
proc = subprocess.Popen([exe, "--no-browser", "--port", str(a.port)], cwd=work, env=env, stdout=log, stderr=subprocess.STDOUT)
pid = proc.pid
ready = None
for _ in range(120):
    if proc.poll() is not None:
        break
    try:
        get("/api/health", 5)
        ready = time.time()
        break
    except Exception:
        time.sleep(0.5)
if ready is None:
    log.close()
    print(open(os.path.join(work, "server.log"), errors="replace").read()[-3000:])
    print(f"{a.name}: the program did not start (exit {proc.poll()})")
    proc.kill()
    sys.exit(1)

result = {
    "name": a.name,
    "platform": sys.platform,
    "mode": "playback" if a.play else "live",
    "env": {k: v for k, v in (kv.partition("=")[::2] for kv in a.env)},
    "start_ms": round((ready - t0) * 1000),
    "at_start": procstat.snap(pid),
}
samples = []
polls = []
loaded_at = None
cams_bytes = 0
next_poll = 0.0
end = ready + a.minutes * 60
crashed = None
while time.time() < end:
    now = time.time()
    if proc.poll() is not None:
        crashed = proc.returncode
        break
    if now >= next_poll:
        next_poll = now + 30
        try:
            body, ms = get("/api/globe")
            polls.append({"t": round(now - ready, 1), "ms": round(ms, 1), "bytes": len(body)})
        except Exception as e:
            polls.append({"t": round(now - ready, 1), "error": str(e)[:120]})
        if not cams_bytes:
            try:
                cams_bytes = len(get("/api/cameras")[0])
            except Exception:
                pass
        if loaded_at is None:
            try:
                h = json.loads(get("/api/health")[0])
                if not any(f["status"] == "loading" for f in h["feeds"]):
                    loaded_at = now - ready
            except Exception:
                pass
    try:
        s = procstat.snap_tree(pid)
        s["t"] = round(now - ready, 1)
        samples.append(s)
    except Exception as e:
        crashed = f"sampling failed: {e}"
        break
    time.sleep(2)

if crashed is None and a.record:
    # The recording is written once the feeds have loaded; give it up to five more minutes.
    for _ in range(150):
        if os.path.exists(a.record) and os.path.getsize(a.record) > 0:
            break
        try:
            get("/api/globe")
        except Exception:
            pass
        time.sleep(2)
    result["recorded"] = os.path.exists(a.record) and os.path.getsize(a.record) > 0

# How long one answer takes to build, and the CPU it costs.
bench = {}
if crashed is None:
    for path in ("/api/globe", "/api/health"):
        try:
            c0 = procstat.snap(pid)["cpu_s"]
            times = [get(path)[1] for _ in range(10)]
            c1 = procstat.snap(pid)["cpu_s"]
            bench[path] = {"median_ms": round(statistics.median(times), 1), "cpu_ms_each": round((c1 - c0) * 100, 1)}
        except Exception as e:
            bench[path] = {"error": str(e)[:120]}
result["bench"] = bench

what = {}
try:
    d = json.loads(get("/api/globe")[0])
    what = {k: len(d.get(k) or []) for k in ("events", "planes", "ships", "sats", "vehicles", "strikes", "pois", "side", "passes", "dossiers")}
    what["globe_kb"] = round(len(json.dumps(d)) / 1024)
    c = json.loads(get("/api/cameras")[0])
    what["cameras"] = len(c.get("cams") or [])
    what["cameras_kb"] = round(cams_bytes / 1024)
    h = json.loads(get("/api/health")[0])
    what["feeds_ok"] = h.get("feeds_ok")
    what["feeds"] = len(h.get("feeds") or [])
except Exception as e:
    what["error"] = str(e)[:200]
result["data"] = what

end_snap = procstat.snap(pid) if proc.poll() is None else {}
if a.keep and crashed is None:
    print(json.dumps({"pid": pid}))
else:
    proc.terminate()
    try:
        proc.wait(15)
    except subprocess.TimeoutExpired:
        proc.kill()
log.close()

data_dir = os.path.join(work, "data")
disk = {"total": procstat.dir_size(data_dir)}
if os.path.isdir(data_dir):
    for e in sorted(os.listdir(data_dir)):
        p = os.path.join(data_dir, e)
        disk[e] = procstat.dir_size(p) if os.path.isdir(p) else os.path.getsize(p)
result["disk"] = disk


def mb(x):
    return round(x / 1048576, 1)


if samples:
    # Steady: after the feeds have loaded (or the second half of the run, if they never all did).
    cut = loaded_at if loaded_at is not None else samples[-1]["t"] / 2
    steady = [s for s in samples if s["t"] >= cut] or samples
    span = steady[-1]["t"] - steady[0]["t"]
    total = samples[-1]["t"] - samples[0]["t"]
    cpu_rates = [
        (b["cpu_s"] - x["cpu_s"]) / max(b["t"] - x["t"], 0.1) * 100 for x, b in zip(samples, samples[1:])
    ]
    result.update(
        {
            "loaded_s": None if loaded_at is None else round(loaded_at),
            "rss_mb_start": mb(samples[0]["rss"]),
            "rss_mb_steady": mb(statistics.median(s["rss"] for s in steady)),
            "rss_mb_end": mb(samples[-1]["rss"]),
            "rss_mb_peak": mb(max([s["rss"] for s in samples] + [end_snap.get("peak", 0)])),
            "private_mb_steady": mb(statistics.median(s["private"] for s in steady)),
            "cpu_pct_avg": round((samples[-1]["cpu_s"] - samples[0]["cpu_s"]) / max(total, 0.1) * 100, 1),
            "cpu_pct_steady": round((steady[-1]["cpu_s"] - steady[0]["cpu_s"]) / max(span, 0.1) * 100, 1),
            "cpu_pct_peak": round(max(cpu_rates or [0]), 1),
            "cpu_s_total": round(samples[-1]["cpu_s"], 1),
            "threads_max": max(s["threads"] for s in samples),
            "threads_end": samples[-1]["threads"],
            "handles_max": max(s["handles"] for s in samples),
            "handles_end": samples[-1]["handles"],
            "children_max": max(s.get("children", 0) for s in samples),
            "minutes": round(total / 60, 1),
            "disk_mb": mb(disk["total"]),
            "globe_ms_median": bench.get("/api/globe", {}).get("median_ms"),
            "health_ms_median": bench.get("/api/health", {}).get("median_ms"),
            "globe_cpu_ms": bench.get("/api/globe", {}).get("cpu_ms_each"),
        }
    )
    # Every 15th sample is enough to draw the curve.
    result["curve"] = [[s["t"], mb(s["rss"]), round(s["cpu_s"], 2)] for s in samples[::15]]
result["polls"] = polls[:40]
result["crashed"] = crashed

with open(os.path.join(a.out, f"server-{a.name}.json"), "w") as f:
    json.dump(result, f, indent=1)
print(
    f"{a.name}: rss steady {result.get('rss_mb_steady')} MB, peak {result.get('rss_mb_peak')} MB, "
    f"cpu {result.get('cpu_pct_steady')}% steady, threads {result.get('threads_end')}, handles {result.get('handles_end')}, "
    f"disk {result.get('disk_mb')} MB, /api/globe {result.get('globe_ms_median')} ms, data {what}"
)
if crashed is not None:
    print(open(os.path.join(work, "server.log"), errors="replace").read()[-4000:])
    print(f"{a.name}: the program stopped on its own ({crashed})")
    sys.exit(1)
