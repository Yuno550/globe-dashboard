#!/usr/bin/env python3
"""Turns the CI preview bundle plus the repo's web/ folder into a static site.
usage: build_site.py <bundle dir> <repo web dir> <out dir> [build name]

With a build name, every file but index.html goes in a folder named after the
build (v-<name>/), so a browser never mixes a new page with old cached files.
Binary files are written as base64 text, the only way the preview host serves
them: each 3D model on its own, and the map tiles in small packs, so a close-up
downloads only what it shows."""
import base64, json, os, shutil, sys, time

bundle, web, out = sys.argv[1:4]
build = sys.argv[4] if len(sys.argv) > 4 else ""
sub = f"v-{build}/" if build else ""
shutil.rmtree(out, ignore_errors=True)
files = os.path.join(out, sub)
os.makedirs(files)
# The stylesheets and every page script (boot.js imports the rest).
for f in sorted(x for x in os.listdir(web) if x.endswith((".js", ".css"))):
    shutil.copy(os.path.join(web, f), files)
os.makedirs(os.path.join(files, "models"), exist_ok=True)
for f in ["plane-sprites.png", "ship-sprites.png"]:
    shutil.copy(os.path.join(web, "models", f), os.path.join(files, "models", f))
shutil.copytree(os.path.join(bundle, "pkg"), os.path.join(files, "pkg"))
shutil.copytree(os.path.join(web, "data"), os.path.join(files, "data"))
os.makedirs(os.path.join(files, "tex"))
for f in os.listdir(os.path.join(bundle, "tex")):
    shutil.copy(os.path.join(bundle, "tex", f), os.path.join(files, "tex", f))


def b64(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as o:
        o.write(base64.b64encode(data).decode())


# Models: one file each.
models = sorted(f[:-6] for f in os.listdir(os.path.join(web, "models")) if f.endswith(".gmesh"))
for m in models:
    b64(os.path.join(files, "models", m + ".b64.txt"), open(os.path.join(web, "models", m + ".gmesh"), "rb").read())

# Tiles: packs of about 1.5 MB, filled in address order so neighbours share a pack.
PACK = 1_500_000
tiles, troot = {}, os.path.join(bundle, "tiles")
for d, _, fs in os.walk(troot):
    for f in fs:
        if f.endswith(".part"):
            continue
        p = os.path.join(d, f)
        tiles[os.path.relpath(p, troot).replace(os.sep, "/")] = p
idx, buf, n = {}, bytearray(), 0
for key in sorted(tiles):
    b = open(tiles[key], "rb").read()
    if buf and len(buf) + len(b) > PACK:
        b64(os.path.join(files, "tiles", f"pack-{n}.b64.txt"), bytes(buf))
        buf, n = bytearray(), n + 1
    idx[key] = [n, len(buf), len(b)]
    buf += b
if buf:
    b64(os.path.join(files, "tiles", f"pack-{n}.b64.txt"), bytes(buf))

# Raw payloads: one raw.json (id -> text) from a recording, or one file per id.
raw_json, raw_dir = os.path.join(bundle, "api", "raw.json"), os.path.join(bundle, "api", "raw")
raw = json.load(open(raw_json, encoding="utf-8")) if os.path.exists(raw_json) else {}
if os.path.isdir(raw_dir):
    raw.update({f[:-4]: open(os.path.join(raw_dir, f), encoding="utf-8", errors="replace").read() for f in os.listdir(raw_dir)})

cities_path = os.path.join(bundle, "api", "cities3d.json")
cities = json.load(open(cities_path)) if os.path.exists(cities_path) else ["New York"]
api = {
    "globe": json.load(open(os.path.join(bundle, "api/globe.json"))),
    "history": json.load(open(os.path.join(bundle, "api/history.json"))),
    "voice": json.load(open(os.path.join(bundle, "api/voice-status.json"))),
    "ask": json.load(open(os.path.join(bundle, "api/ask-status.json"))),
    "cameras": (json.load(open(os.path.join(bundle, "api/cameras.json")))
                if os.path.exists(os.path.join(bundle, "api/cameras.json"))
                else {"feeds": {}, "cams": []}),
    "raw": raw,
    "packs": {"tiles": idx, "models": models, "cities": cities},
}
json.dump(api, open(os.path.join(files, "api.json"), "w"), separators=(",", ":"))
# The page's clock starts at the moment the live feeds were recorded.
captured = api["globe"].get("recorded_at") or api["globe"]["generated_at"]
recorded = time.strftime("%Y-%m-%d %H:%M UTC", time.gmtime(captured / 1000))
shell = (open(os.path.join(os.path.dirname(__file__), "index.html")).read()
         .replace("__CAPTURED_AT__", str(int(captured)))
         .replace("__RECORDED__", recorded)
         .replace("__DIR__", sub)
         .replace("__BUILD__", build or "dev"))
open(os.path.join(out, "index.html"), "w").write(shell)
print("models", len(models), "tiles", len(tiles), "packs", n + 1 if tiles else 0, "raw", len(api["raw"]), "cities", cities)
total = 0
for d, _, fs in os.walk(out):
    for f in fs:
        total += os.path.getsize(os.path.join(d, f))
print("files", sum(len(fs) for _, _, fs in os.walk(out)), "bytes", total)
