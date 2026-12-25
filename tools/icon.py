"""Draws the sign of the program into crates/app/assets, as a picture and as an icon for Windows.

    python tools/icon.py
"""
from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "crates/app/assets"


def wave(y):
    """Points of one wall, from the left edge to the right one, in the units of the sign (17 wide)."""
    out, x = [], 1.0
    for a, b, c, d in [((0, 0), (2.6, -3.4), (5, 3.4), (7.5, 0))] * 2:
        for i in range(60):
            t = i / 60
            k = [(1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t**3]
            out.append((x + sum(k[j] * p[0] for j, p in enumerate((a, b, c, d))), y + sum(k[j] * p[1] for j, p in enumerate((a, b, c, d)))))
        x += 7.5
    return out + [(16.0, y)]


def sign(n):
    s = max(1, 2048 // n)
    big = n * s
    im = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, big - 1, big - 1), big * 0.18, fill=(0x1C, 0x1C, 0x1C, 255))
    # Small pictures need thicker lines and less air around them.
    air = 0.12 if n <= 24 else 0.17
    k = big * (1 - 2 * air) / 17
    w = k * (2.3 if n <= 24 else 1.9)
    at = lambda p: (big * air + p[0] * k, big * air + p[1] * k)
    frame = (*at((0.8, 0.8)), *at((16.2, 16.2)))
    walls = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    w_draw = ImageDraw.Draw(walls)
    for y in (5.7, 11.3):
        points = [at(p) for p in wave(y)]
        for x, q in points:
            w_draw.ellipse((x - w / 2, q - w / 2, x + w / 2, q + w / 2), fill=(0x7F, 0xE3, 0xBB, 255))
        w_draw.line(points, fill=(0x7F, 0xE3, 0xBB, 255), width=round(w))
    f = k * (1.8 if n <= 24 else 1.5)
    # The walls end at the frame.
    inside = Image.new("L", (big, big), 0)
    ImageDraw.Draw(inside).rounded_rectangle(frame, k * 0.8, fill=255)
    im.paste(walls, (0, 0), Image.composite(walls.getchannel("A"), Image.new("L", (big, big), 0), inside))
    d.rounded_rectangle(frame, k * 0.8, outline=(0xE4, 0xE4, 0xE4, 255), width=round(f))
    return im.resize((n, n), Image.LANCZOS)


OUT.mkdir(exist_ok=True)
sign(256).save(OUT / "icon.png", optimize=True)
sizes = [16, 20, 24, 32, 48, 64, 256]
all = [sign(n) for n in sizes]
all[-1].save(OUT / "latticewright.ico", sizes=[(n, n) for n in sizes], append_images=all[:-1])
