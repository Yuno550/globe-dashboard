# CI helper (not shipped): reads the page's own "3D view" lines from a shoot.mjs run and
# checks that the camera's eye was above the ground under it, once tiles were on screen.
# Usage: python3 high_ground.py <name> <shoot output>
import re
import sys

name, path = sys.argv[1:3]
line = re.compile(r"page: 3D view: (\d+) of \d+ tiles drawn.* eye (-?\d+) m, ground (-?\d+) m, under the eye (-?\d+) m")
seen = [tuple(map(int, m.groups())) for m in map(line.search, open(path, encoding="utf-8")) if m]
seen = [s for s in seen if s[0] > 0]
if not seen:
    print(f"HIGH GROUND {name}: no tiles were drawn, nothing to check")
    sys.exit(0)
for drawn, eye, ground, under in seen:
    print(f"HIGH GROUND {name}: {drawn} tiles, eye {eye} m, ground {ground} m, under the eye {under} m")
# The camera answers a new tile one frame after it is drawn, so the last line (all loaded) is the one that counts.
_, eye, _, under = seen[-1]
if eye <= under:
    sys.exit(f"HIGH GROUND {name}: the eye is under the ground")
