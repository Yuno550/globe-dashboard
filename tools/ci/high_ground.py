# CI helper (not shipped): reads the page's own "3D view" lines from a shoot.mjs run and
# checks that the camera stood on the ground's height with its eye above the ground under it.
# Usage: python3 high_ground.py <name> <shoot output> <lowest ground> <highest ground>
# Only a server that is out (tiles that failed, or no heights) is a SKIP; anything else fails.
import re
import sys

name, path, low, high = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
line = re.compile(
    r"page: 3D view: (\d+) of \d+ tiles drawn, \d+ kept, \d+ loading, (\d+) failed,"
    r" eye (-?\d+) m, ground (-?\d+) m, under the eye (-?\d+|NaN) m"
)
seen = [m.groups() for m in map(line.search, open(path, encoding="utf-8")) if m]
if not seen:
    sys.exit(f"HIGH GROUND {name}: the page never reported its 3D view")
for drawn, failed, eye, ground, under in seen:
    print(f"HIGH GROUND {name}: {drawn} tiles, {failed} failed, eye {eye} m, ground {ground} m, under the eye {under} m")
# The camera answers a new tile one frame after it is drawn, so the last line (all loaded) is the one that counts.
drawn, failed, eye, ground, under = seen[-1]
if drawn == "0":
    if failed == "0":
        sys.exit(f"HIGH GROUND {name}: no tiles were drawn")
    print(f"SKIP high ground {name}: the map tiles failed to load")
elif under == "NaN":
    print(f"SKIP high ground {name}: no ground heights came")
elif not low <= int(ground) <= high:
    sys.exit(f"HIGH GROUND {name}: the camera stands at {ground} m, not {low} to {high} m")
elif int(eye) <= int(under):
    sys.exit(f"HIGH GROUND {name}: the eye is under the ground")
