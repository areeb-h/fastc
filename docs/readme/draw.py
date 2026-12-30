#!/usr/bin/env python3
"""Draws the pictures of README.md, light and dark, into this folder.

Text becomes shapes, so the pictures look the same everywhere. Needs
`pip install fonttools brotli`. Change a number here and in README.md
together, then run `python3 docs/readme/draw.py`.
"""
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

HERE = Path(__file__).resolve().parent
FONTS = HERE.parents[1] / "website" / "fonts"
W = 640
LOGO_ON = [(0, 0), (1, 0), (3, 0), (4, 0), (3, 1), (2, 2), (1, 3), (0, 4), (1, 4), (3, 4), (4, 4)]
LOGO_ZERO = [(2, 0), (2, 4)]
TWO = "M0 2.6V2.1A2.1 2.1 0 0 1 2.1 0H2.9A2.1 2.1 0 0 1 5 2.1C5 2.9 4.7 3.4 4.1 3.9L2.75 5H5V6.5A.5 .5 0 0 1 4.5 7H.5A.5 .5 0 0 1 0 6.5V5.05L2.75 2.75C3 2.5 3.1 2.35 3.1 2.2C3.1 1.95 2.9 1.8 2.6 1.8H2.45C2.1 1.8 1.95 2 1.95 2.3V2.6z"
SEVEN = "M.5 0H4.5A.5 .5 0 0 1 5 .5V2L2.95 7H.75L2.8 2H0V.5A.5 .5 0 0 1 .5 0z"
LIGHT = dict(ink="#08122f", soft="#4a5678", on="#0047ab", zero="#7fb0ff", mine="#0047ab", bar="#9fb0d6")
DARK = dict(ink="#ffffff", soft="#a9b7da", on="#eef4ff", zero="#4b86ea", mine="#5b9bff", bar="#5f74a8")


class Face:
    def __init__(self, file, weight):
        self.font = instantiateVariableFont(TTFont(FONTS / file), {"wght": weight})
        self.set = self.font.getGlyphSet()
        self.map = self.font.getBestCmap()
        self.em = self.font["head"].unitsPerEm

    def width(self, text, size):
        return sum(self.set[self.map[ord(c)]].width for c in text) * size / self.em

    def draw(self, text, x, y, size, fill, end=False):
        k = size / self.em
        x -= self.width(text, size) if end else 0
        pen = SVGPathPen(self.set, ntos=lambda n: f"{n:.1f}".rstrip("0").rstrip("."))
        for c in text:
            glyph = self.set[self.map[ord(c)]]
            glyph.draw(TransformPen(pen, (k, 0, 0, -k, x, y)))
            x += glyph.width * k
        return f'<path fill="{fill}" d="{pen.getCommands()}"/>'


BOLD, MEDIUM, PLAIN = Face("geist.woff2", 600), Face("geist.woff2", 500), Face("geist.woff2", 400)
CODE = Face("jetbrains-mono.woff2", 450)


def save(name, height, label, parts, width=W):
    body = "\n".join(parts)
    (HERE / name).write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" '
        f'height="{height}" role="img" aria-label="{label}">\n{body}\n</svg>\n', encoding="utf-8")


def banner(name, c):
    s = 24
    x0 = (W - (5 * s + 12 + 10.75 * 13.6)) / 2
    parts = []
    for cells, fill in ((LOGO_ON, c["on"]), (LOGO_ZERO, c["zero"])):
        for x, y in cells:
            parts.append(f'<rect x="{x0 + (x + .06) * s:.2f}" y="{14 + (y + .06) * s:.2f}" width="{.88 * s:.2f}" '
                         f'height="{.88 * s:.2f}" rx="{.24 * s:.2f}" fill="{fill}"/>')
    g = 13.6
    x, y = x0 + 5 * s + 12, 14 + (5 * s - 7 * g) / 2
    parts.append(f'<g fill="{c["ink"]}" transform="translate({x:.2f} {y:.2f}) scale({g})"><path d="{TWO}"/>'
                 f'<path transform="translate(5.75)" d="{SEVEN}"/></g>')
    for text, face, size, y, fill in (("Native performance.", BOLD, 46, 200, c["ink"]),
                                      ("Correctness by design.", BOLD, 46, 252, c["on"] if c is LIGHT else "#8db8ff")):
        parts.append(face.draw(text, (W - face.width(text, size)) / 2, y, size, fill))
    save(name, 274, "Z27. Native performance. Correctness by design.", parts)


def bars(name, c, title, note, rows, unit="", win=None):
    parts = [BOLD.draw(title, 0, 30, 27, c["ink"]), PLAIN.draw(note, 0, 60, 19, c["soft"])]
    top = max(v for _, v in rows)
    y = 80
    for who, v in rows:
        parts.append(MEDIUM.draw(who, 0, y + 27, 21, c["ink"]))
        w = 420 * v / top
        parts.append(f'<rect x="70" y="{y}" width="{w:.1f}" height="38" rx="{min(7, w / 2):.1f}" '
                     f'fill="{c["mine"] if who == "Z27" else c["bar"]}"/>')
        parts.append(MEDIUM.draw(f"{v:,}{unit}", 82 + w, y + 27, 21, c["ink"]))
        y += 47
    save(name, y, title + ". " + "; ".join(f"{w} {v:,}{unit}" for w, v in rows), parts)


def caught():
    key, typ, text, plain, soft, red, green = "#8db8ff", "#7fe0ff", "#8fe3cf", "#eef3ff", "#a9b7da", "#ff8a6b", "#8fe3cf"
    size, step = 18.5, 30
    code = [
        [("fn ", key), ("listen(port: ", plain), ("int", typ), (") = print(", plain), ('"listening on {port}"', text), (")", plain)],
        [],
        [("fn ", key), ("main() {", plain)],
        [("    port = ", plain), ('"80a"', text), (".to_int()", plain)],
        [("    listen(port)", plain)],
        [("}", plain)],
    ]
    said = [
        [("error: ", red), ("expected int, found int?", plain)],
        [("       (argument 1 of `listen`)", plain)],
        [(" --> port.fc:5:12", soft)],
        [("5 |     listen(port)", soft)],
        [("  |            ^^^^", red)],
        [("help: ", green), ("it may be `none`: use `?`, `catch`,", plain)],
        [("      `if let` or `match`", plain)],
    ]
    def lines(rows, y):
        out = []
        for row in rows:
            x = 28
            for t, fill in row:
                out.append(CODE.draw(t, x, y, size, fill))
                x += CODE.width(t, size)
            assert x < W - 16, (x, row)
            y += step
        return out, y
    a, y = lines(code, 46)
    split = y - 8
    b, y = lines(said, split + 42)
    h = y - 4
    save("caught.svg", h, "A program that reads the port number 80a, and the compiler refusing it: "
         "expected int, found int?; it may be none: use ?, catch, if let or match",
         [f'<rect width="{W}" height="{h}" rx="16" fill="#061233"/>',
          f'<path fill="#0c1d4a" d="M0 {split}H{W}V{h - 16}a16 16 0 0 1-16 16H16a16 16 0 0 1-16-16z"/>'] + a + b)


for kind, colours in (("light", LIGHT), ("dark", DARK)):
    banner(f"banner-{kind}.svg", colours)
    bars(f"database-{kind}.svg", colours, "Web requests that read a database", "A second. More is better.",
         [("Z27", 180556), ("Rust", 95034), ("Go", 82827)])
    bars(f"tasks-{kind}.svg", colours, "Work to run 65,536 sleeping tasks", "Milliseconds of processor time. Less is better. Coming in 0.4.0.",
         [("Z27", 28), ("Rust", 193), ("Go", 300)], " ms")
caught()
