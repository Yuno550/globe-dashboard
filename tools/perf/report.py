#!/usr/bin/env python3
"""CI helper (not shipped): joins the measurements in a folder into perf.json
and prints them as tables, with a warning for anything large.

usage: report.py <folder> [--label "Linux"]

Reads server-*.json (server_perf.py), page.json (page_perf.mjs) and
models.json (models_perf.py). Never fails on the numbers.
"""
import glob
import json
import os
import subprocess
import sys

folder = sys.argv[1]
label = sys.argv[sys.argv.index("--label") + 1] if "--label" in sys.argv else sys.platform
out = {"label": label, "platform": sys.platform, "server": {}, "page": {}, "models": None}
try:
    out["commit"] = subprocess.run(["git", "rev-parse", "--short", "HEAD"], capture_output=True, text=True).stdout.strip()
except Exception:
    pass
for p in sorted(glob.glob(os.path.join(folder, "server-*.json"))):
    d = json.load(open(p, encoding="utf-8"))
    out["server"][d["name"]] = d
if os.path.exists(os.path.join(folder, "page.json")):
    out["page"] = json.load(open(os.path.join(folder, "page.json"), encoding="utf-8")).get("scenes", {})
if os.path.exists(os.path.join(folder, "models.json")):
    out["models"] = json.load(open(os.path.join(folder, "models.json"), encoding="utf-8"))

warnings = []


def warn(cond, text):
    if cond:
        warnings.append(text)


def table(title, cols, rows):
    print(f"\n== {title} ({label})")
    widths = [max(len(str(c)), *(len(str(r[i])) for r in rows)) if rows else len(str(c)) for i, c in enumerate(cols)]
    print("  ".join(str(c).ljust(w) for c, w in zip(cols, widths)))
    print("  ".join("-" * w for w in widths))
    for r in rows:
        print("  ".join(str(v).ljust(w) for v, w in zip(r, widths)))


def v(x):
    return "-" if x is None else x


rows = []
for name, d in out["server"].items():
    rows.append([
        name, d.get("mode"), v(d.get("minutes")), v(d.get("rss_mb_start")), v(d.get("rss_mb_steady")), v(d.get("rss_mb_peak")),
        v(d.get("private_mb_steady")), v(d.get("cpu_pct_steady")), v(d.get("cpu_pct_peak")), v(d.get("threads_end")),
        v(d.get("handles_end")), v(d.get("disk_mb")), v(d.get("globe_ms_median")), v(d.get("globe_cpu_ms")), v(d.get("health_ms_median")),
        v(d.get("loaded_s")),
    ])
    s = d.get("data", {})
    rows[-1].append(f"{s.get('planes', '?')} planes, {s.get('ships', '?')} ships, {s.get('vehicles', '?')} vehicles, {s.get('cameras', '?')} cams, {s.get('events', '?')} pins, {s.get('globe_kb', '?')} KB")
    warn((d.get("rss_mb_steady") or 0) > 400, f"server {name}: {d.get('rss_mb_steady')} MB resident when steady")
    warn((d.get("rss_mb_peak") or 0) > 800, f"server {name}: peak {d.get('rss_mb_peak')} MB")
    warn((d.get("cpu_pct_steady") or 0) > 15, f"server {name}: {d.get('cpu_pct_steady')}% of one core when steady")
    warn((d.get("threads_end") or 0) > 120, f"server {name}: {d.get('threads_end')} threads")
    warn((d.get("handles_end") or 0) > 3000, f"server {name}: {d.get('handles_end')} handles")
    warn((d.get("disk_mb") or 0) > 1024, f"server {name}: {d.get('disk_mb')} MB on disk")
    warn((d.get("globe_ms_median") or 0) > 250, f"server {name}: /api/globe takes {d.get('globe_ms_median')} ms")
    warn(d.get("crashed") is not None, f"server {name}: CRASHED ({d.get('crashed')})")
table(
    "Server (the program): MB, % of one CPU core",
    ["run", "mode", "min", "rss start", "rss steady", "rss peak", "private", "cpu% steady", "cpu% peak", "threads", "handles",
     "disk MB", "/api/globe ms", "globe cpu ms", "/api/health ms", "loaded s", "data"],
    rows,
)

rows = []
for name, d in out["page"].items():
    rows.append([
        name, d.get("total_mb"), d.get("renderer_mb"), d.get("gpu_process_mb"), d.get("js_heap_used_mb"), d.get("wasm_mb"),
        d.get("gpu_textures_mb"), d.get("textures"), d.get("gpu_buffers_mb"), d.get("buffers"), d.get("dom_nodes"),
        d.get("frame_ms_mean"), d.get("frame_ms_p95"), d.get("draws_per_frame"), d.get("renderer_cpu_pct"), d.get("total_cpu_pct"),
    ])
    warn((d.get("total_mb") or 0) > 1500, f"page {name}: browser uses {d.get('total_mb')} MB in all")
    warn((d.get("js_heap_used_mb") or 0) > 150, f"page {name}: JS heap {d.get('js_heap_used_mb')} MB")
    warn((d.get("wasm_mb") or 0) > 400, f"page {name}: WebAssembly memory {d.get('wasm_mb')} MB")
    warn((d.get("gpu_textures_mb") or 0) > 400, f"page {name}: ~{d.get('gpu_textures_mb')} MB of GPU textures")
    warn((d.get("gpu_buffers_mb") or 0) > 300, f"page {name}: ~{d.get('gpu_buffers_mb')} MB of GPU buffers")
    warn((d.get("dom_nodes") or 0) > 5000, f"page {name}: {d.get('dom_nodes')} page elements")
table(
    "Page in headless Chrome (software GPU, so frame times are far slower than on a real GPU)",
    ["scene", "total MB", "renderer", "GPU proc", "JS heap", "wasm", "GPU tex MB", "tex", "GPU buf MB", "bufs", "DOM",
     "frame ms", "p95 ms", "draws", "renderer cpu%", "all cpu%"],
    rows,
)

if out["models"]:
    m = out["models"]
    table("Full build with local models", ["step", "rss MB (with helpers)", "own rss", "private", "threads", "helpers", "peak so far", "call ms"],
          [[s["step"], s["rss_mb"], s["own_rss_mb"], s["private_mb"], s["threads"], s["helpers"], s["peak_mb"], s.get("call_ms", "")] for s in m["steps"]])
    if m["steps"]:
        warn(m["steps"][-1]["rss_mb"] > m["steps"][0]["rss_mb"] * 1.5 + 100, f"models: {m['steps'][-1]['rss_mb']} MB still held after letting go (idle was {m['steps'][0]['rss_mb']} MB)")
        warn(m.get("peak_mb", 0) > 4096, f"models: peak {m.get('peak_mb')} MB")

out["warnings"] = warnings
print()
for w in warnings:
    # GitHub shows these as warnings on the run page.
    print(f"::warning title=Performance ({label})::{w}")
if not warnings:
    print("No large numbers.")
with open(os.path.join(folder, "perf.json"), "w") as f:
    json.dump(out, f, indent=1)
print(f"\nperf.json written ({os.path.getsize(os.path.join(folder, 'perf.json'))} bytes)")
print("PERFJSON " + json.dumps({k: out[k] for k in ("label", "commit")} | {
    "server": {n: {k: d.get(k) for k in ("rss_mb_start", "rss_mb_steady", "rss_mb_peak", "private_mb_steady", "cpu_pct_steady", "cpu_pct_peak", "threads_end", "handles_end", "disk_mb", "globe_ms_median", "globe_cpu_ms", "health_ms_median", "data")} for n, d in out["server"].items()},
    "page": {n: {k: d.get(k) for k in ("total_mb", "renderer_mb", "gpu_process_mb", "js_heap_used_mb", "wasm_mb", "gpu_textures_mb", "gpu_buffers_mb", "frame_ms_mean", "frame_ms_p95", "draws_per_frame", "total_cpu_pct")} for n, d in out["page"].items()},
    "models": out["models"],
}))
