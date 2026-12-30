#!/usr/bin/env python3
"""Draws the pictures of README.md into this folder: wide and for phones,
for light and dark pages.

Text becomes shapes, so the pictures look the same everywhere. Needs
`pip install fonttools brotli uharfbuzz`. Change a number or a sentence
here and in README.md's alternative texts together, then run
`python3 docs/readme/draw.py`.
"""
from io import BytesIO
from pathlib import Path

import uharfbuzz as hb
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

HERE = Path(__file__).resolve().parent
FONTS = HERE.parents[1] / "website" / "fonts"
TWO = "M0.173 4.058L0.136 4.087L0.109 4.116L0.092 4.143L0.075 4.179L0.063 4.226L0.06 4.264L0.063 4.734L0.071 4.77L0.085 4.805L0.104 4.838L0.128 4.867L0.156 4.892L0.188 4.912L0.222 4.927L0.259 4.936L0.302 4.94L3.698 4.94L3.741 4.936L3.805 4.915L3.838 4.896L3.872 4.867L3.896 4.838L3.915 4.805L3.929 4.77L3.937 4.734L3.94 4.298L3.929 4.23L3.912 4.188L3.872 4.133L3.844 4.108L3.812 4.088L3.77 4.071L3.734 4.063L3.698 4.06L2.338 4.059L2.309 4.05L2.274 4.02L2.259 3.993L2.254 3.963L2.262 3.919L2.29 3.882L3.136 3.193L3.298 3.049L3.407 2.94L3.553 2.773L3.636 2.661L3.678 2.598L3.722 2.525L3.786 2.4L3.849 2.245L3.89 2.107L3.91 2.018L3.932 1.87L3.938 1.776L3.937 1.593L3.926 1.479L3.907 1.366L3.882 1.258L3.848 1.15L3.807 1.046L3.759 0.947L3.704 0.851L3.643 0.759L3.575 0.672L3.501 0.59L3.422 0.514L3.337 0.443L3.249 0.378L3.139 0.31L3.042 0.258L2.939 0.212L2.833 0.172L2.724 0.137L2.611 0.109L2.496 0.088L2.378 0.072L2.27 0.064L2.142 0.06L1.747 0.062L1.518 0.08L1.406 0.095L1.298 0.116L1.178 0.146L1.074 0.178L0.984 0.211L0.885 0.254L0.791 0.303L0.684 0.369L0.608 0.423L0.526 0.491L0.435 0.582L0.375 0.652L0.31 0.739L0.241 0.853L0.193 0.951L0.157 1.04L0.122 1.149L0.095 1.259L0.079 1.369L0.082 1.414L0.091 1.45L0.106 1.484L0.144 1.538L0.177 1.568L0.209 1.587L0.271 1.609L0.314 1.614L0.713 1.626L0.756 1.624L0.791 1.616L0.825 1.603L0.857 1.585L0.906 1.542L0.927 1.512L0.946 1.473L0.97 1.384L0.998 1.308L1.033 1.242L1.064 1.2L1.107 1.153L1.145 1.121L1.212 1.076L1.262 1.05L1.356 1.012L1.42 0.992L1.544 0.965L1.621 0.954L1.779 0.942L2.221 0.942L2.295 0.949L2.425 0.97L2.494 0.987L2.6 1.024L2.662 1.052L2.749 1.103L2.797 1.138L2.865 1.198L2.902 1.24L2.956 1.314L2.996 1.39L3.018 1.446L3.042 1.531L3.053 1.594L3.06 1.7L3.056 1.776L3.044 1.858L3.016 1.962L2.973 2.06L2.913 2.159L2.834 2.262L2.767 2.337L2.656 2.445L2.528 2.554z"
SEVEN = "M0.302 0.06L0.259 0.064L0.222 0.073L0.188 0.088L0.133 0.128L0.108 0.156L0.088 0.188L0.071 0.23L0.063 0.266L0.06 0.698L0.063 0.734L0.071 0.77L0.088 0.812L0.128 0.867L0.162 0.896L0.222 0.927L0.259 0.936L0.302 0.94L2.856 0.94L2.886 0.945L2.914 0.958L2.936 0.979L2.95 1.006L2.956 1.036L2.948 1.08L1.39 4.601L1.376 4.641L1.369 4.706L1.373 4.743L1.385 4.785L1.4 4.818L1.421 4.849L1.445 4.876L1.499 4.913L1.533 4.927L1.568 4.936L1.611 4.94L2.042 4.94L2.087 4.936L2.125 4.925L2.161 4.909L2.194 4.887L2.217 4.866L2.242 4.835L2.264 4.795L3.92 1.065L3.937 1.006L3.94 0.967L3.94 0.302L3.936 0.259L3.927 0.222L3.912 0.188L3.892 0.156L3.867 0.128L3.838 0.104L3.805 0.085L3.77 0.071L3.702 0.06z"
Z = ["11o11", "00010", "00100", "01000", "11o11"]

LIGHT = dict(ink="#08122f", soft="#4a5678", mine="#0047ab", bar="#9fb0d6", card="#eef3fd", line="#d3ddf1", tag="#dfeaff")
DARK = dict(ink="#ffffff", soft="#b3c0e0", mine="#5b9bff", bar="#5f74a8", card="#101c3f", line="#26365f", tag="#1b3270")


def num(n):
    return f"{n:.1f}".rstrip("0").rstrip(".") if n else "0"


class Face:
    """One weight of a font. `space` is letter spacing, in ems."""

    def __init__(self, file, weight, space=0.0, code=False):
        font = instantiateVariableFont(TTFont(FONTS / file), {"wght": weight})
        font.flavor = None
        out = BytesIO()
        font.save(out)
        self.font = hb.Font(hb.Face(out.getvalue()))
        self.em, self.space = self.font.face.upem, space
        self.features = {"calt": False, "liga": False} if code else {"kern": True}

    def shape(self, text):
        buf = hb.Buffer()
        buf.add_str(text)
        buf.guess_segment_properties()
        hb.shape(self.font, buf, self.features)
        return zip(buf.glyph_infos, buf.glyph_positions)

    def width(self, text, size):
        return sum(p.x_advance / self.em + self.space for _, p in self.shape(text)) * size

    def draw(self, text, x, y, size, fill):
        k, path = size / self.em, []
        point = lambda px, py, ox: f"{num(ox + px * k)} {num(y - py * k)}"
        for info, pos in self.shape(text):
            ox = x + pos.x_offset * k
            for op, pts in self.font.get_glyph_shape(info.codepoint) if hasattr(self.font, "get_glyph_shape") else self.outline(info.codepoint):
                path.append(op + " ".join(point(px, py, ox) for px, py in pts))
            x += pos.x_advance * k + self.space * size
        return f'<path fill="{fill}" d="{"".join(path)}"/>'

    def outline(self, glyph):
        ops = []
        funcs = hb.DrawFuncs()
        funcs.set_move_to_func(lambda x, y, d: ops.append(("M", [(x, y)])))
        funcs.set_line_to_func(lambda x, y, d: ops.append(("L", [(x, y)])))
        funcs.set_quadratic_to_func(lambda a, b, x, y, d: ops.append(("Q", [(a, b), (x, y)])))
        funcs.set_cubic_to_func(lambda a, b, c, e, x, y, d: ops.append(("C", [(a, b), (c, e), (x, y)])))
        funcs.set_close_path_func(lambda d: ops.append(("z", [])))
        self.font.draw_glyph(glyph, funcs, None)
        return ops

    def wrap(self, text, size, width):
        lines, line = [], ""
        for word in text.split():
            longer = f"{line} {word}".strip()
            if line and self.width(longer, size) > width:
                lines.append(line)
                line = word
            else:
                line = longer
        return lines + [line]


HEAD = Face("geist.woff2", 600, -.035)
BOLD = Face("geist.woff2", 600, -.015)
MEDIUM = Face("geist.woff2", 500, -.005)
PLAIN = Face("geist.woff2", 400)
CODE = Face("jetbrains-mono.woff2", 450, 0, True)


def rect(x, y, w, h, r, fill, extra=""):
    return f'<rect x="{num(x)}" y="{num(y)}" width="{num(w)}" height="{num(h)}" rx="{num(r)}" fill="{fill}"{extra}/>'


def bits(rows, x, y, s, on, zero=None):
    return "".join(rect(x + (i + .06) * s, y + (j + .06) * s, .88 * s, .88 * s, .24 * s, on if c == "1" else zero)
                   for j, row in enumerate(rows) for i, c in enumerate(row) if c != "0")


def logo(x, y, s, on, zero, ink):
    return bits(Z, x, y, s, on, zero) + (
        f'<g fill="{ink}" transform="translate({num(x + 5.6 * s)} {num(y)}) scale({s})">'
        f'<path d="{TWO}"/><path transform="translate(4.35)" d="{SEVEN}"/></g>')


def save(name, w, h, label, parts):
    label = label.replace("&", "&amp;").replace('"', "&quot;").replace("<", "&lt;")
    (HERE / name).write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {num(w)} {num(h)}" width="{num(w)}" '
                             f'height="{num(h)}" role="img" aria-label="{label}">\n' + "\n".join(parts) + "\n</svg>\n", encoding="utf-8")


KEY, TYPE, TEXT, WHITE, SOFT, RED = "#8db8ff", "#7fe0ff", "#8fe3cf", "#eef3ff", "#a9b7da", "#ff8a6b"
PROGRAM = [
    [("fn ", KEY), ("listen(port: ", WHITE), ("int", TYPE), (") = print(port)", WHITE)], [],
    [("fn ", KEY), ("main() {", WHITE)],
    [("    port = ", WHITE), ('"80a"', TEXT), (".to_int()", WHITE)],
    [("    listen(port)", WHITE)], [("}", WHITE)]]
ANSWER = [
    [("error: ", RED), ("expected int, found int?", WHITE)],
    [("       (argument 1 of `listen`)", WHITE)],
    [(" --> port.fc:5:12", SOFT)], [("5 |     listen(port)", SOFT)], [("  |            ^^^^", RED)],
    [("help: ", TEXT), ("it may be `none`: use `?`,", WHITE)], [("      `catch`, `if let` or `match`", WHITE)]]


def terminal(x, y, w, size, pad):
    step = size * 1.62
    top = pad * 2 + step * (len(PROGRAM) - 1) + size * .75
    h = top + pad * 2 + step * (len(ANSWER) - 1) + size * .75
    out = [rect(x, y, w, h, 14, "#061233"),
           f'<path fill="#0d1f52" d="M{num(x)} {num(y + top)}h{num(w)}v{num(h - top - 14)}a14 14 0 0 1-14 14h{num(28 - w)}a14 14 0 0 1-14-14z"/>']
    for rows, at in ((PROGRAM, y + pad), (ANSWER, y + top + pad)):
        for i, row in enumerate(rows):
            tx = x + pad
            for text, fill in row:
                out.append(CODE.draw(text, tx, at + size * .75 + i * step, size, fill))
                tx += CODE.width(text, size)
            assert tx <= x + w - pad + 1, (tx, row)
    return out, h


def hero(name, w, wide):
    pad = 48 if wide else 28
    card_w = 368 if wide else w - 2 * pad
    size, line = (44, 47) if wide else (41, 45)
    s = 17 if wide else 15.5
    card_x = w - pad - card_w if wide else pad
    lines = ["Native", "performance.", "Correctness", "by design."] if wide else ["Native performance.", "Correctness", "by design."]
    sub = ["Reads like a script. Builds small native", "programs. Finds your mistakes first."]
    card, card_h = terminal(card_x, 0, card_w, 14 if wide else 14.6, 24 if wide else 22)
    if wide:
        h = card_h + 2 * pad
        y = pad
    else:
        size = 37
        while max(HEAD.width(t, size) for t in lines) > w - 2 * pad:
            size -= .5
        line, y = size * 1.1, 34
    parts = [rect(0, 0, w, h, 22, "#0047ab") if wide else "", logo(pad, y, s, "#ffffff", "#7fb0ff", "#ffffff")]
    y += 5 * s + (36 if wide else 34) + size * .72
    for i, text in enumerate(lines):
        parts.append(HEAD.draw(text, pad - 2, y + i * line, size, "#ffffff"))
    y += (len(lines) - 1) * line + (40 if wide else 38)
    subsize = 17 if wide else 17.5
    for i, text in enumerate(sub if wide else PLAIN.wrap(" ".join(sub), subsize, w - 2 * pad)):
        parts.append(PLAIN.draw(text, pad, y + i * 25, subsize, "#d5e4ff"))
        last = y + i * 25
    if not wide:
        pushed = last + 30
        h = pushed + card_h + pad
        parts[0] = rect(0, 0, w, h, 20, "#0047ab")
    parts.append(f'<g transform="translate(0 {num(pad if wide else pushed)})">' + "".join(card) + "</g>")
    save(name, w, h, "Z27. Native performance. Correctness by design. A program uses the text 80a as a port number, and the compiler "
         "refuses it: expected int, found int?; it may be none: use ?, catch, if let or match.", parts)


CARDS = [
    (["01110", "00010", "00110", "00000", "00100"], "Nothing forgotten", "If a value can be missing or a step can fail, you deal with it, or it doesn’t build."),
    (["01110", "10001", "10001", "10001", "01110"], "No garbage collector", "And no memory rules to learn. Memory is freed as soon as nobody needs it."),
    (["00000", "11111", "00000", "11111", "00000"], "Money that adds up", "Exact decimals are part of the language, and you say how to round."),
    (["01110", "01010", "11111", "11011", "11111"], "Secrets that stay secret", "They can’t be printed or logged, and they’re wiped from memory when you’re done.")]


def cards(name, w, wide, c):
    gap, pad = 16, 28 if wide else 24
    cw = (w - gap) / 2 if wide else w
    size, lead = 16.5, 25
    text = [PLAIN.wrap(t[2], size, cw - 2 * pad) for t in CARDS]
    rows = max(map(len, text)) if wide else None
    parts, y = [], 0
    for i, (icon, title, _) in enumerate(CARDS):
        n = rows or len(text[i])
        h = pad + 35 + 24 + 17 + 14 + lead * n + pad - 10
        x = (i % 2) * (cw + gap) if wide else 0
        parts += [rect(x, y, cw, h, 16, c["card"]), bits(icon, x + pad - 1, y + pad, 7, c["mine"]),
                  BOLD.draw(title, x + pad, y + pad + 35 + 24 + 14, 21, c["ink"])]
        for j, t in enumerate(text[i]):
            parts.append(PLAIN.draw(t, x + pad, y + pad + 35 + 24 + 14 + 32 + j * lead, size, c["soft"]))
        if not wide or i % 2:
            y += h + gap
    save(name, w, y - gap, " ".join(f"{t}. {b}" for _, t, b in CARDS), parts)


CHARTS = [
    ("Web requests with a database", "A second. More is better.", [("Z27", 180556), ("Rust", 95034), ("Go", 82827)], "", None),
    ("Plain web requests", "A second. More is better.", [("Z27", 285486), ("Rust", 248509), ("Go", 190399)], "", None),
    ("Running 65,536 sleeping tasks", "Milliseconds of work. Less is better.", [("Z27", 28), ("Rust", 193), ("Go", 300)], " ms", "In 0.4.0"),
    ("Reading JSON", "Milliseconds. Less is better.", [("Z27", 26.01), ("Rust", 16.09), ("Go", 75.68)], " ms", "Rust wins")]
SIZES = [("23 KiB", "Hello World"), ("201 KiB", "a whole web server"), ("11.4 MB", "the compiler, installed")]


def numbers(name, w, wide, c):
    gap = 56 if wide else 0
    cw = (w - gap) / 2 if wide else w
    parts, y = [], 0
    for i, (title, note, rows, unit, tag) in enumerate(CHARTS):
        x = (i % 2) * (cw + gap) if wide else 0
        parts += [BOLD.draw(title, x, y + 18, 20.5, c["ink"]), PLAIN.draw(note, x, y + 43, 15.5, c["soft"])]
        if tag:
            tw = MEDIUM.width(tag, 14) + 20
            parts += [rect(x + cw - tw, y - 1, tw, 26, 8, c["tag"]), MEDIUM.draw(tag, x + cw - tw + 10, y + 17, 14, c["ink"])]
        room, top = cw - 50 - 78, max(v for _, v in rows)
        for j, (who, v) in enumerate(rows):
            by = y + 60 + j * 40
            parts += [MEDIUM.draw(who, x, by + 21.500, 16, c["ink"]),
                      rect(x + 50, by, room * v / top, 32, min(7, room * v / top / 2), c["mine"] if who == "Z27" else c["bar"]),
                      MEDIUM.draw(f"{v:,}{unit}", x + 60 + room * v / top, by + 21.500, 16, c["ink"])]
        if not wide or i % 2:
            y += 172 + (48 if wide else 44)
    parts.append(rect(0, y - 6, w, 1.5, 0, c["line"]))
    y += 36
    if wide:
        for i, (big, what) in enumerate(SIZES):
            x = i * (w + 20) / 3
            parts += [HEAD.draw(big, x - 1, y + 32, 43, c["mine"]), PLAIN.draw(what, x, y + 62, 16.5, c["soft"])]
        y += 70
    else:
        for big, what in SIZES:
            parts += [HEAD.draw(big, 0, y + 26, 34, c["mine"]), PLAIN.draw(what, 168, y + 25, 16.5, c["soft"])]
            y += 50
        y -= 14
    save(name, w, y + 20, ". ".join(f"{t}: " + ", ".join(f"{a} {b:,}{u}" for a, b in r) for t, _, r, u, _ in CHARTS)
         + ". Sizes: " + ", ".join(f"{b} {a}" for a, b in SIZES), parts)


for wide, w in ((True, 880), (False, 440)):
    end = "wide" if wide else "phone"
    hero(f"hero-{end}.svg", w, wide)
    for kind, colours in (("light", LIGHT), ("dark", DARK)):
        cards(f"cards-{end}-{kind}.svg", w, wide, colours)
        numbers(f"numbers-{end}-{kind}.svg", w, wide, colours)


def badge(name, left, right):
    """Like GitHub's own badges, which stand beside it."""
    a, b = MEDIUM.width(left, 11.5) + 14, MEDIUM.width(right, 11.5) + 14
    save(name, a + b, 20, f"{left}: {right}", [
        rect(0, 0, a + b, 20, 3, "#0047ab"),
        f'<path fill="#444d56" d="M3 0H{num(a)}V20H3a3 3 0 0 1-3-3V3a3 3 0 0 1 3-3z"/>',
        MEDIUM.draw(left, 7, 14.2, 11.5, "#ffffff"), MEDIUM.draw(right, a + 7, 14.2, 11.5, "#ffffff")])


badge("badge-release.svg", "release", "v0.3.3")
badge("badge-license.svg", "license", "Apache-2.0 WITH Swift-exception")
