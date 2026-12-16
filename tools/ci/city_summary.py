"""Print what one converted city square (GCM1) holds, and fail if it holds nothing."""
import json
import struct
import sys

b = open(sys.argv[1], "rb").read()
if b[:4] != b"GCM1":
    sys.exit(f"not a city square: {b[:80]!r}")
south, west, dlat, dlon, lat0, lon0 = struct.unpack_from("<6d", b, 4)
(jl,) = struct.unpack_from("<I", b, 52)
meta = json.loads(b[56 : 56 + jl])
(grid,) = struct.unpack_from("<H", b, 56 + jl)
o = 58 + jl
nbits = (grid * grid + 7) // 8
covered = sum(bin(x).count("1") for x in b[o : o + nbits])
o += nbits
(n,) = struct.unpack_from("<I", b, o)
o += 4
tris = pts = 0
tallest = 0.0
for _ in range(n):
    cx, cy, base, np_, nt = struct.unpack_from("<3f2I", b, o)
    o += 20
    zs = struct.unpack_from(f"<{np_ * 3}f", b, o)[2::3]
    tallest = max(tallest, max(zs) if zs else 0.0)
    o += np_ * 12 + nt * 12
    pts += np_
    tris += nt
assert o == len(b), f"{len(b) - o} bytes left over"
print(f"square {south:.4f},{west:.4f} size {dlat * 3600:.0f}x{dlon * 3600:.0f} arcsec")
print(f"cities {meta['cities']} license {meta['license']!r}")
print(f"credit {meta['credit']!r}")
print(f"buildings {n} points {pts} triangles {tris} tallest {tallest:.0f} m covered cells {covered} of {grid * grid}")
if n < 100 or tris < 1000:
    sys.exit("too few buildings for central Shibuya")
