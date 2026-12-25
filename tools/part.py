"""Writes link.stl: a flat link of 100 x 40 x 14 mm with two holes of 12 mm, as a CAD program would
export it. Something to try the way for an own file with.

    python tools/part.py link.stl
"""
import math
import struct
import sys

HALF, THICK, R, N = 20.0, 14.0, 6.0, 64


def outline(cx):
    """Points on the outer square and on the hole, in pairs."""
    outer, inner = [], []
    for i in range(N):
        a = 2 * math.pi * i / N
        c, s = math.cos(a), math.sin(a)
        k = HALF / max(abs(c), abs(s))
        outer.append((cx + k * c, k * s))
        inner.append((cx + R * c, R * s))
    return outer, inner


flat = []  # triangles seen from above, counter-clockwise
walls = []  # edges of the outside, with the material on their left
for cx, side in ((-30.0, 1), (30.0, -1)):
    outer, inner = outline(cx)
    for i in range(N):
        j = (i + 1) % N
        flat += [(inner[i], outer[i], outer[j]), (inner[i], outer[j], inner[j])]
        walls.append((inner[j], inner[i]))
        # The side towards the middle is not part of the outside.
        if not all(abs(p[0] - (cx + side * HALF)) < 1e-9 for p in (outer[i], outer[j])):
            walls.append((outer[i], outer[j]))
left = sorted({p for t in flat for p in t if abs(p[0] + 10.0) < 1e-9}, key=lambda p: p[1])
right = sorted({p for t in flat for p in t if abs(p[0] - 10.0) < 1e-9}, key=lambda p: p[1])
for i in range(len(left) - 1):
    flat += [(left[i], right[i], right[i + 1]), (left[i], right[i + 1], left[i + 1])]
walls += [(left[0], right[0]), (right[-1], left[-1])]

triangles = []
for a, b, c in flat:
    triangles.append([(*a, THICK), (*b, THICK), (*c, THICK)])
    triangles.append([(*a, 0.0), (*c, 0.0), (*b, 0.0)])
for a, b in walls:
    triangles.append([(*a, 0.0), (*b, 0.0), (*b, THICK)])
    triangles.append([(*a, 0.0), (*b, THICK), (*a, THICK)])

with open(sys.argv[1], "wb") as f:
    f.write(b"link".ljust(80) + struct.pack("<I", len(triangles)))
    for t in triangles:
        f.write(struct.pack("<3f", 0, 0, 0))
        for p in t:
            f.write(struct.pack("<3f", *p))
        f.write(b"\0\0")
