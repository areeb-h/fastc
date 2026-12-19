#!/usr/bin/env python3
"""Compares the runtime's str.upper() and str.lower() (ADR 0120) with
Python's, whose Unicode version gen-case-tables.py pins: every code point
alone, between letters and before a capital sigma, random strings of
letters, marks and sigmas, and bytes that aren't UTF-8 (kept as they are).

    python3 -I scripts/check-case-mapping.py [CC [FLAG…]]

for example `clang -fsanitize=address,undefined -fno-sanitize-recover=all`.
"""
import random
import subprocess
import sys
import tempfile
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RT = ROOT / "runtime"
HARNESS = r'''
#include "fastc/rt.h"
#include <stdlib.h>
/* Each input line: a mode byte (U or L), then the text; the result is
 * written with its length first, so any byte survives. */
int main(void) {
    fc_rt_init(false);
    static char line[1 << 20];
    usize n;
    while (fread(&n, sizeof n, 1, stdin) == 1) {
        if (n > sizeof line || fread(line, 1, n, stdin) != n) return 2;
        FcStr *s = fc_str_new(line + 1, n - 1);
        FcStr *r = line[0] == 'U' ? fc_str_upper(s) : fc_str_lower(s);
        fwrite(&r->len, sizeof r->len, 1, stdout);
        fwrite(r->ptr, 1, r->len, stdout);
        fc_str_release(s);
        fc_str_release(r);
    }
    return 0;
}
'''


def cases():
    rng = random.Random(120)
    cps = [cp for cp in range(0x110000) if not 0xD800 <= cp <= 0xDFFF]
    for cp in cps:
        c = chr(cp)
        yield c
        yield "a" + c + "\u03a3"
        yield "\u03a3" + c + "b"
    pool = [chr(cp) for cp in cps if chr(cp).upper() != chr(cp) or chr(cp).lower() != chr(cp)]
    marks = [chr(cp) for cp in cps if unicodedata.category(chr(cp)) in ("Mn", "Me", "Cf", "Lm", "Sk")] + ["'", ".", ":", "\u00ad"]
    for _ in range(200000):
        n = rng.randrange(1, 12)
        yield "".join(rng.choice((rng.choice(pool), rng.choice(marks), "\u03a3", " ", "x")) for _ in range(n))


def main():
    cc = sys.argv[1:] or ["cc"]
    if unicodedata.unidata_version != "15.1.0":
        sys.exit(f"Unicode {unicodedata.unidata_version}: ADR 0120 pins 15.1.0 (Python 3.13)")
    with tempfile.TemporaryDirectory() as tmp:
        src, exe = Path(tmp) / "case.c", Path(tmp) / "case"
        src.write_text(HARNESS)
        srcs = [str(p) for p in sorted((RT / "src").glob("*.c"))]
        subprocess.run([*cc, "-std=gnu11", "-O2", "-I", str(RT / "include"), str(src), *srcs, "-lm", "-o", str(exe)], check=True)
        inputs, want = [], []
        for text in cases():
            for mode, convert in ((b"U", str.upper), (b"L", str.lower)):
                inputs.append(mode + text.encode())
                want.append(convert(text).encode())
        # Bytes that aren't UTF-8 are kept; the letters around them map.
        for raw in (b"a\xffb", b"\xc3", b"\xe2\x82", b"\xed\xa0\x80\xc3\xa9", b"\xf4\x90\x80\x80z", b"\xc0\xafA", b"\xce\xa3\xff"):
            inputs.append(b"U" + raw)
            want.append(b"".join(bytes([x]) if x >= 0x80 else bytes([x]).upper() for x in raw).replace(b"\xc3\xa9", b"\xc3\x89"))
        payload = b"".join(len(i).to_bytes(8, sys.byteorder) + i for i in inputs)
        out = subprocess.run([str(exe)], input=payload, capture_output=True, check=True).stdout
        got, at = [], 0
        while at < len(out):
            n = int.from_bytes(out[at:at + 8], sys.byteorder)
            got.append(out[at + 8:at + 8 + n])
            at += 8 + n
        bad = [(i, g, w) for i, (g, w) in enumerate(zip(got, want)) if g != w]
        if len(got) != len(want) or bad:
            for i, g, w in bad[:10]:
                print(f"input {inputs[i]!r}: got {g!r}, want {w!r}")
            sys.exit(f"{len(bad)} of {len(want)} differ ({len(got)} answered)")
        print(f"{len(want)} conversions agree with Python {sys.version.split()[0]} (Unicode {unicodedata.unidata_version})")


if __name__ == "__main__":
    main()
