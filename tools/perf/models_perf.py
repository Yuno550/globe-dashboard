#!/usr/bin/env python3
"""CI helper (not shipped): memory of the full build (voice + Ask) with its
local models loaded, and after they are let go.

usage: models_perf.py --dir <folder with the full program> --out <folder> [--port 8797]
                      [--idle-s 45]

Starts the program in <dir> (where earlier steps left the downloaded models),
then: idle; speech to text with Parakeet (downloaded if missing; Moonshine on an
x86 processor without VNNI, where the app keeps Parakeet's int8 files off); read aloud
with Kokoro; one Ask answer with the local model. It measures the program
(and the speech helper, if one runs) after each step, then waits for the
models to be let go after MODEL_IDLE_S seconds without use, and finally asks
the program to let go of them by deleting the speech model. Writes
<out>/models.json. Exits non-zero only if the program crashed.
"""
import argparse
import json
import os
import subprocess
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import procstat  # noqa: E402

ap = argparse.ArgumentParser()
ap.add_argument("--dir", required=True)
ap.add_argument("--out", required=True)
ap.add_argument("--port", type=int, default=8797)
ap.add_argument("--idle-s", type=int, default=45)
a = ap.parse_args()
os.makedirs(a.out, exist_ok=True)
U = f"http://127.0.0.1:{a.port}"
H = {"x-requested-with": "globe"}
exe = os.path.join(a.dir, "northern-lights.exe" if sys.platform.startswith("win") else "northern-lights")


def call(path, method="GET", body=None, ctype=None, timeout=600):
    req = urllib.request.Request(U + path, data=body, method=method, headers=dict(H, **({"content-type": ctype} if ctype else {})))
    t = time.perf_counter()
    with urllib.request.urlopen(req, timeout=timeout) as r:
        out = r.read()
    return out, round((time.perf_counter() - t) * 1000)


env = dict(os.environ, OPEN_BROWSER="false", AUTO_UPDATE="false", MODEL_IDLE_S=str(a.idle_s))
log = open(os.path.join(a.out, "models-server.log"), "wb")
proc = subprocess.Popen([exe, "--no-browser", "--port", str(a.port)], cwd=a.dir, env=env, stdout=log, stderr=subprocess.STDOUT)
for _ in range(60):
    try:
        call("/api/health", timeout=5)
        break
    except Exception:
        time.sleep(1)
steps = []
peak = 0


def mb(x):
    return round(x / 1048576, 1)


def note(step, extra=None):
    global peak
    if proc.poll() is not None:
        raise SystemExit(f"the program stopped on its own during '{step}' (exit {proc.returncode})")
    s = procstat.snap_tree(proc.pid)
    own = procstat.snap(proc.pid)
    peak = max(peak, own["peak"], s["rss"])
    row = {"step": step, "rss_mb": mb(s["rss"]), "own_rss_mb": mb(own["rss"]), "private_mb": mb(s["private"]),
           "threads": s["threads"], "helpers": s.get("children", 0), "peak_mb": mb(peak)}
    row.update(extra or {})
    steps.append(row)
    print(json.dumps(row))


def installed(kind, mid):
    d = json.loads(call(f"/api/{kind}/status")[0])
    m = [x for x in d.get("models", [d]) if x.get("id") == mid]
    return bool(m and m[0].get("installed"))


def ensure(kind, mid, path):
    if installed(kind, mid):
        return
    call(path, "POST")
    for _ in range(240):
        if installed(kind, mid):
            return
        time.sleep(5)
    raise SystemExit(f"{mid} did not download")


try:
    time.sleep(20)
    note("idle, no model loaded")
    # Parakeet where it fits this processor; the app keeps it off on x86 without VNNI.
    vs = json.loads(call("/api/voice/status")[0])
    print("processor:", vs.get("cpu", "?"))
    fits = [m for m in vs.get("models", []) if m.get("id") == "parakeet" and m.get("fits", True)]
    sid, sname = ("parakeet", "Parakeet") if fits else ("moonshine", "Moonshine")
    ensure("voice", sid, f"/api/voice/download?id={sid}")
    call(f"/api/voice/use?id={sid}", "POST")
    # Two seconds of quiet as 16 kHz samples: enough to load the model and run it.
    clip = b"\x00\x00\x00\x00" * 32000
    _, ms = call("/api/voice/stt?lang=en", "POST", clip, "application/octet-stream")
    note(f"speech model loaded ({sname})", {"call_ms": ms})
    try:
        ensure("speak", "kokoro", "/api/speak/download")
        _, ms = call("/api/speak", "POST", json.dumps({"text": "Fly to Tokyo."}).encode(), "application/json")
        note("+ read-aloud voice (Kokoro)", {"call_ms": ms})
    except Exception as e:  # noqa: BLE001
        print("read aloud skipped:", e)
    ensure("ask", "qwen3-1.7b", "/api/ask/download")
    _, ms = call("/api/ask", "POST", json.dumps({"q": "What is the capital of France?"}).encode(), "application/json")
    note("+ Ask model (Qwen3 1.7B)", {"call_ms": ms})
    # Let go after MODEL_IDLE_S without use (if this build does that).
    t0 = time.time()
    while time.time() - t0 < a.idle_s + 60:
        time.sleep(5)
        if procstat.snap_tree(proc.pid)["rss"] < max(x["rss_mb"] for x in steps) * 1048576 * 0.6:
            break
    note(f"after {round(time.time() - t0)} s unused", {"idle_s": a.idle_s})
    call(f"/api/voice/delete?id={sid}", "POST")
    time.sleep(5)
    note("after the speech model is deleted (everything let go)")
finally:
    proc.terminate()
    try:
        proc.wait(15)
    except subprocess.TimeoutExpired:
        proc.kill()
    log.close()
    with open(os.path.join(a.out, "models.json"), "w") as f:
        json.dump({"platform": sys.platform, "steps": steps, "peak_mb": mb(peak)}, f, indent=1)
