#!/usr/bin/env python3
"""Turns the CI preview bundle plus the repo's web/ folder into a static site.
usage: build_site.py <bundle dir> <repo web dir> <out dir>"""
import json, os, shutil, sys
bundle, web, out = sys.argv[1:4]
shutil.rmtree(out, ignore_errors=True)
os.makedirs(out)
for f in ["styles.css", "boot.js", "calm.js", "mix.js"]:
    shutil.copy(os.path.join(web, f), out)
shutil.copytree(os.path.join(bundle, "pkg"), os.path.join(out, "pkg"))
shutil.copytree(os.path.join(web, "data"), os.path.join(out, "data"))
os.makedirs(os.path.join(out, "tex"))
for f in os.listdir(os.path.join(bundle, "tex")):
    shutil.copy(os.path.join(bundle, "tex", f), os.path.join(out, "tex", f))

def pack(files, name):
    idx, off = {}, 0
    with open(os.path.join(out, name), "wb") as o:
        for key, path in sorted(files.items()):
            b = open(path, "rb").read()
            o.write(b)
            idx[key] = [off, len(b)]
            off += len(b)
    return idx

models = {f[:-6]: os.path.join(web, "models", f) for f in os.listdir(os.path.join(web, "models")) if f.endswith(".gmesh")}
tiles = {}
troot = os.path.join(bundle, "tiles")
for d, _, fs in os.walk(troot):
    for f in fs:
        p = os.path.join(d, f)
        tiles[os.path.relpath(p, troot).replace(os.sep, "/")] = p
idx = {"models": pack(models, "models.bin"), "tiles": pack(tiles, "tiles.bin")}
import base64
for n in ["models", "tiles"]:
    b = open(os.path.join(out, n + ".bin"), "rb").read()
    open(os.path.join(out, n + ".b64.txt"), "w").write(base64.b64encode(b).decode())
    os.remove(os.path.join(out, n + ".bin"))
api = {
    "globe": json.load(open(os.path.join(bundle, "api/globe.json"))),
    "history": json.load(open(os.path.join(bundle, "api/history.json"))),
    "voice": json.load(open(os.path.join(bundle, "api/voice-status.json"))),
    "ask": json.load(open(os.path.join(bundle, "api/ask-status.json"))),
    "raw": {f[:-4]: open(os.path.join(bundle, "api/raw", f), encoding="utf-8", errors="replace").read()
            for f in os.listdir(os.path.join(bundle, "api/raw"))},
    "packs": idx,
}
json.dump(api, open(os.path.join(out, "api.json"), "w"), separators=(",", ":"))
shell = open(os.path.join(os.path.dirname(__file__), "index.html")).read().replace("__CAPTURED_AT__", str(int(api["globe"]["generated_at"])))
open(os.path.join(out, "index.html"), "w").write(shell)
print("models", len(models), "tiles", len(tiles), "raw", len(api["raw"]))
for d, _, fs in os.walk(out):
    for f in fs:
        p = os.path.join(d, f); print(f"{os.path.getsize(p):>10}  {os.path.relpath(p, out)}")
