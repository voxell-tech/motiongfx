#!/usr/bin/env python3
"""Draws the MotionGfx logo. Writes the SVGs next to this file:

    python3 logo.py

and, given the website's checkout, its logo and icons too (the favicons
need rsvg-convert):

    python3 logo.py path/to/motiongfx_site

dark is for dark backgrounds, light for light ones, and icon is the dark
one on a black rounded square. voxell.dev has copies of dark and light.

The mark is a curve (two cubic Béziers joined at the x) that ends in an
arrowhead, crossed by a straight 45° bar. Every end is cut flat or at
45°. The colour fades along each line's own length, from cyan to the
ink: the curve from its start to the arrowhead, the bar from its bottom
up. Both are halfway along at the x, so they cross in the same colour.

SVG has no gradient that follows a curve, so the curve is drawn as short
pieces, each with a straight gradient of its own.
"""

import math
import struct
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).parent

# monokai_vox: its blue (a cyan) to the ink, on dark and on light pages.
DARK = ("#78dce8", "#fcfcfa")
LIGHT = ("#1c8ca8", "#111012")
# One colour that shows up on both, for where nothing can switch.
PLAIN = ("#229ab5", "#229ab5")

SEG1 = ((28, 58), (50.1, 12.8), (62.1, 42.7), (76, 77))
SEG2 = ((76, 77), (89.9, 111.3), (98.4, 132.6), (136, 95))
TIP = SEG2[3]
PIECES = 12  # to each Bézier


def lab(c):
    v = [int(c[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    r, g, b = [x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in v]
    l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b) ** (1 / 3)
    m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b) ** (1 / 3)
    s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b) ** (1 / 3)
    return (
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    )


def unlab(L, a, b):
    l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3
    m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3
    s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3
    rgb = (
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    )
    enc = [12.92 * x if x <= 0.0031308 else 1.055 * x ** (1 / 2.4) - 0.055 for x in rgb]
    return "#" + "".join(f"{round(min(1, max(0, x)) * 255):02x}" for x in enc)


def at(p, t):
    u = 1 - t
    w = (u**3, 3 * u * u * t, 3 * u * t * t, t**3)
    return tuple(sum(k * q[i] for k, q in zip(w, p)) for i in (0, 1))


def sub(p, a, b):
    """The Bézier's piece from a to b."""

    def blossom(*ts):
        q = list(p)
        for t in ts:
            q = [
                tuple(x + (y - x) * t for x, y in zip(m, n)) for m, n in zip(q, q[1:])
            ]
        return q[0]

    return blossom(a, a, a), blossom(a, a, b), blossom(a, b, b), blossom(b, b, b)


def length(p, t=1.0, n=400):
    pts = [at(p, t * i / n) for i in range(n + 1)]
    return sum(math.dist(a, b) for a, b in zip(pts, pts[1:]))


def f(*v):
    return " ".join(f"{x:.2f}".rstrip("0").rstrip(".") for x in v)


def mark(colours, h=4.5, key="g"):
    """The mark, in strokes 2h wide."""
    c0, c1 = map(lab, colours)

    def colour(t):
        return unlab(*(a + (b - a) * t for a, b in zip(c0, c1)))

    defs, out = [], []

    def grad(p, q, t0, t1, stops=1):
        i = f"{key}{len(defs)}"
        s = "".join(
            f'<stop offset="{f(k / stops)}" stop-color="{colour(t0 + (t1 - t0) * k / stops)}"/>'
            for k in range(stops + 1)
        )
        defs.append(
            f'<linearGradient id="{i}" gradientUnits="userSpaceOnUse" '
            f'x1="{f(p[0])}" y1="{f(p[1])}" x2="{f(q[0])}" y2="{f(q[1])}">{s}</linearGradient>'
        )
        return f"url(#{i})"

    def poly(pts, fill):
        out.append(f'<path fill="{fill}" d="M{"L".join(f(*p) for p in pts)}Z"/>')

    # The bar, under the curve: 80 long, cut flat at both ends.
    x, r, w = SEG1[3], 40 / math.sqrt(2), h * math.sqrt(2)
    top, bottom = (x[0] + r, x[1] - r), (x[0] - r, x[1] + r)
    poly(
        [
            (bottom[0] - w, bottom[1]),
            (top[0] - w, top[1]),
            (top[0] + w, top[1]),
            (bottom[0] + w, bottom[1]),
        ],
        grad(bottom, top, 0, 1, 6),
    )

    # The curve, in pieces. Each runs a little under the next, so no
    # seam shows; the first starts early, for its flat cut.
    l1, l2 = length(SEG1), length(SEG2)
    out.append('<g fill="none" stroke-width="%s">' % f(2 * h))
    for seg, l, base in ((SEG1, l1, 0), (SEG2, l2, 0.5)):
        for k in range(PIECES):
            a, b = k / PIECES, (k + 1) / PIECES
            last = seg is SEG2 and k == PIECES - 1
            end = min(1, b + 0.02) - (0.025 if last else 0)
            p = sub(seg, a, end)
            stroke = grad(
                at(seg, a),
                at(seg, b),
                base + 0.5 * length(seg, a) / l if a else base,
                base + 0.5 * length(seg, b) / l,
            )
            d, clip = f"M{f(*p[0])}", ""
            if seg is SEG1 and k == 0:
                dx, dy = (seg[1][i] - seg[0][i] for i in (0, 1))
                n = 8 / math.hypot(dx, dy)
                d = f"M{f(seg[0][0] - dx * n, seg[0][1] - dy * n)}L{f(*p[0])}"
                clip = f' clip-path="url(#{key}c)"'
            c = f"C{f(*p[1])} {f(*p[2])} {f(*p[3])}"
            out.append(f'<path stroke="{stroke}"{clip} d="{d}{c}"/>')
    out.append("</g>")
    defs.append(f'<clipPath id="{key}c"><path d="M0 0H90V57.8H0Z"/></clipPath>')

    # The arrowhead: ink at the tip, a little less along each barb. The
    # top barb's cut lines up with the curve's end.
    rate = 0.5 / l2
    X, Y = TIP
    left, right, up, down = X - h, X + h, Y - h, Y + h
    poly(
        [(119.5, up), (right, up), (right, down), (119.5 + 2 * h, down)],
        grad((X, Y), (119.5, Y), 1, 1 - rate * (X - 119.5)),
    )
    poly(
        [(right, up), (right, 127 + h), (left, 127 - h), (left, down)],
        grad((X, Y), (X, 127 + h), 1, 1 - rate * (32 + h)),
    )
    return f"<defs>{''.join(defs)}</defs>{''.join(out)}"


def svg(box, body):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}">{body}</svg>\n'


# The logo's box, tight to the mark, and a square one for icons, whose
# strokes are heavier.
BOX, SQUARE, HEAVY = "22 29 120 104", "20 22 124 124", 6


def png(source, size):
    return subprocess.run(
        ["rsvg-convert", "-w", str(size), "-h", str(size)],
        input=source.encode(),
        stdout=subprocess.PIPE,
        check=True,
    ).stdout


def repo():
    (HERE / "motiongfx-logo-dark.svg").write_text(svg(BOX, mark(DARK)))
    (HERE / "motiongfx-logo-light.svg").write_text(svg(BOX, mark(LIGHT)))
    tile = '<rect x="2" y="4" width="160" height="160" rx="36"/>'
    (HERE / "motiongfx-icon.svg").write_text(svg("2 4 160 160", tile + mark(DARK)))


def site(root):
    images, favicon = root / "assets/images", root / "assets/favicon"
    (images / "logo.svg").write_text(svg(BOX, mark(DARK)))
    (images / "logo-light.svg").write_text(svg(BOX, mark(LIGHT)))

    # Follows the browser's light or dark mode.
    style = (
        "<style>.d{display:none}@media(prefers-color-scheme:dark)"
        "{.l{display:none}.d{display:inline}}</style>"
    )
    (favicon / "favicon.svg").write_text(
        svg(
            SQUARE,
            f'{style}<g class="l">{mark(LIGHT, HEAVY, "l")}</g>'
            f'<g class="d">{mark(DARK, HEAVY, "d")}</g>',
        )
    )

    # For browsers without SVG favicons.
    plain = svg(SQUARE, mark(PLAIN, HEAVY))
    pngs = [(n, png(plain, n)) for n in (16, 32, 48)]
    head, body = struct.pack("<HHH", 0, 1, len(pngs)), b""
    for n, data in pngs:
        offset = 6 + 16 * len(pngs) + len(body)
        head += struct.pack("<BBBBHHII", n, n, 0, 0, 1, 32, len(data), offset)
        body += data
    (favicon / "favicon.ico").write_bytes(head + body)

    # iOS fills in anything see-through, and rounds the corners itself.
    tile = '<rect x="-20" y="-20" width="220" height="220"/>'
    (favicon / "apple-touch-icon.png").write_bytes(
        png(svg("2 4 160 160", tile + mark(DARK, HEAVY)), 180)
    )


repo()
for root in sys.argv[1:]:
    site(Path(root))
