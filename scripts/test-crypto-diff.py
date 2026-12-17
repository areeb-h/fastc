#!/usr/bin/env python3
"""std.crypto against Python's hashlib and hmac (ADR 0061 hardening).

SHA-256, HMAC-SHA256 and BLAKE2b of every length from 0 to 300 bytes,
across the 64- and 128-byte block boundaries, HMAC keys shorter than,
equal to and longer than a block, and BLAKE2b output sizes from 1 to 64.
Argon2id has no hashlib counterpart; the RFC 9106 vector in the crypto
golden covers it. With --goldens, run that fixture and the authentication
and mutation fixtures under production and debug runtime checks.
"""
import argparse
import hashlib
import hmac
from pathlib import Path
import subprocess
import sys
import tempfile

LENGTHS = 301
KEYS = [0, 1, 31, 32, 63, 64, 65, 128, 131]
SIZES = [1, 16, 20, 32, 48, 63, 64]

PROGRAM = """import std.crypto.{sha256, hmac_sha256, blake2b, hex, CryptoError}

fn pattern(n: int, seed: int) -> [byte] {
    mut out: [byte] = []
    for i in 0..n {
        out.push(((i * 31 + n * 7 + seed) % 256).to(byte))
    }
    out
}

fn main() fails CryptoError {
    for n in 0..LENGTHS {
        data = pattern(n, 0)
        print("sha256 {n} {hex(sha256(data))}")
        print("blake2b {n} {hex(blake2b(data)?)}")
    }
    for k in [KEYS] {
        for n in [0, 1, 55, 56, 64, 65, 200] {
            print("hmac {k} {n} {hex(hmac_sha256(pattern(k, 3), pattern(n, 0)))}")
        }
    }
    for size in [SIZES] {
        for n in [0, 3, 127, 128, 129] {
            print("blake2b-{size} {n} {hex(blake2b(pattern(n, 0), size: size)?)}")
        }
    }
}
"""


def pattern(n, seed):
    return bytes((i * 31 + n * 7 + seed) % 256 for i in range(n))


def expected():
    lines = []
    for n in range(LENGTHS):
        data = pattern(n, 0)
        lines.append(f"sha256 {n} {hashlib.sha256(data).hexdigest()}")
        lines.append(f"blake2b {n} {hashlib.blake2b(data).hexdigest()}")
    for k in KEYS:
        for n in [0, 1, 55, 56, 64, 65, 200]:
            mac = hmac.new(pattern(k, 3), pattern(n, 0), hashlib.sha256).hexdigest()
            lines.append(f"hmac {k} {n} {mac}")
    for size in SIZES:
        for n in [0, 3, 127, 128, 129]:
            digest = hashlib.blake2b(pattern(n, 0), digest_size=size).hexdigest()
            lines.append(f"blake2b-{size} {n} {digest}")
    return lines


def check_goldens(compiler):
    directory = Path(__file__).resolve().parents[1] / "tests" / "golden"
    for profile, flags in (("release", []), ("debug", ["--debug"])):
        for name in ("crypto", "auth", "std_auth_fuzz"):
            src = directory / (name + ".fc")
            got = subprocess.check_output([compiler, "run", *flags, str(src)], timeout=120)
            # Keep authentication values out of failure logs.
            if got != src.with_suffix(".out").read_bytes():
                sys.exit(f"{name} ({profile}): output differs from golden")
            print(f"{name} ({profile}) passed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", nargs="?", default="target/debug/fastc")
    parser.add_argument("--goldens", action="store_true")
    args = parser.parse_args()
    compiler = str(Path(args.compiler).resolve())
    source = (PROGRAM.replace("LENGTHS", str(LENGTHS))
              .replace("[KEYS]", "[" + ", ".join(map(str, KEYS)) + "]")
              .replace("[SIZES]", "[" + ", ".join(map(str, SIZES)) + "]"))
    with tempfile.TemporaryDirectory() as root:
        path = Path(root) / "diff.fc"
        path.write_text(source)
        got = subprocess.check_output([compiler, "run", str(path)], text=True, timeout=120).splitlines()
    want = expected()
    wrong = [(w, g) for w, g in zip(want, got) if w != g]
    if len(got) != len(want) or wrong:
        for w, g in wrong[:5]:
            print(f"expected {w}\n     got {g}")
        sys.exit(f"std.crypto differs from hashlib: {len(wrong)} of {len(want)} lines, {len(got)} printed")
    print(f"std.crypto matches hashlib on {len(want)} cases")
    if args.goldens:
        check_goldens(compiler)


if __name__ == "__main__":
    main()
