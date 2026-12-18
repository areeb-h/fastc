#!/usr/bin/env python3
"""std.crypto against Python's hashlib and hmac, and Argon2id against
outputs recorded from the reference implementation (ADR 0061 hardening).

SHA-256, HMAC-SHA256 and BLAKE2b of every length from 0 to 300 bytes,
across the 64- and 128-byte block boundaries, HMAC keys shorter than,
equal to and longer than a block, and BLAKE2b output sizes from 1 to 64.
Argon2id has no hashlib counterpart. ARGON2 holds outputs computed with
the reference libargon2 (phc-winner-argon2, through
argon2-cffi-bindings' `argon2_ctx`), recorded here so the gate needs no
extra package or network: odd lane counts, memory that isn't a multiple
of 4 KiB per lane, outputs from 4 to 5000 bytes (H' past 64 bytes), and
cases with a secret and associated data. Outputs over 64 bytes are
recorded as their SHA-256, which this script checks against hashlib in
the same run. `--record` prints the table again from the reference
implementation, when argon2-cffi-bindings is installed. With --goldens,
run the crypto, authentication and mutation fixtures under production
and debug runtime checks.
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

# (memory KiB, passes, lanes, output bytes, then the lengths of the
# password, salt, secret and data, each `pattern(n, seed)` with seeds 1 to
# 4) and the reference output: hex, or the SHA-256 of outputs over 64 bytes.
ARGON2 = [
    (8, 1, 1, 32, 0, 8, 0, 0, "ecc5d44fe87713d2fde31c4a3e291ba5735892a44be2b7ebc06e55e2de3fc8c0"),
    (9, 1, 1, 32, 1, 16, 0, 0, "ad38f2baba062186d331aace7dcd0ed65f72193e9882893278bb7672bd6e5caa"),
    (15, 2, 1, 4, 7, 8, 8, 0, "4922fcc7"),
    (16, 1, 2, 16, 13, 16, 0, 5, "6e8d14759b273a3c6370178e04d88ea3"),
    (19, 1, 2, 32, 32, 33, 32, 0, "55611a06a3a77c09b6db1bec1fe18f2cb1a3fe1cd305c76a257e7db4b3033f42"),
    (33, 3, 4, 32, 32, 16, 8, 12, "60cf8f4f8d9c9cd911d30a1670585092973b21bb89a0db8855115c1024246258"),
    (64, 1, 8, 64, 40, 16, 0, 100, "2000f725f85ffdb81d2e2e52579127c589b15e6ecbcadb13ee1a104e79e3593852094b33c33ee1375c59e2b45d83068b43742b563b48971595e130fb5054a012"),
    (100, 2, 3, 65, 79, 33, 8, 5, "sha256:53a1dc91c64a191fcf736e20a3db1cd37da288ac5bfe5d25e16582b5118a084b"),
    (128, 1, 1, 96, 3, 16, 32, 0, "sha256:9a8e6c764b5005474e722f77fde794520f5dd91b754ddc6060cd73fc4264f2a4"),
    (128, 1, 1, 97, 5, 8, 0, 100, "sha256:7df672158d6484a91e4ecad6c6eea4da397610b576a1949a8eeb48b29e623b8b"),
    (128, 1, 1, 128, 64, 16, 8, 5, "sha256:88c6a35704f137dd096c4e7cb1b4c19f11f7eb9ab20cab53ea57c7d1bee724dc"),
    (256, 1, 1, 1024, 20, 16, 0, 0, "sha256:13333ba23b9db16eff31a63ea27af2ef13672f53f885201e08c0eee91648b77b"),
    (300, 2, 5, 33, 11, 33, 32, 100, "a28a739d8833413c22144cd6bc1be97a7f0efb7fe295ef1717146b21a1f11c71f5"),
    (1024, 1, 1, 32, 0, 16, 8, 0, "ec7e21bd93d492c1a5b022dd49f306002f571a7e7e2feddd26751be2ae8abdc2"),
    (1024, 3, 2, 1000, 50, 8, 0, 5, "sha256:2d028f4100e587505547ede2e600e671af5fff352b4336b5b5ae289e4c771747"),
    (2048, 1, 4, 32, 16, 16, 32, 12, "1206ffd90d00f9cd6a7bdee4595faee2096c13445b0d62aa8fc1edda7df1a9c5"),
    (512, 4, 1, 5000, 9, 16, 8, 100, "sha256:a282dd3662130da52823657d6864ee7e23609f53b3dc1038b99df14ca0edab0b"),
    (1000, 1, 7, 31, 72, 33, 0, 0, "80e702cb563c8625c023d3f99410e3c1e3e821d4f68ca03855cb5c84348bd4"),
    (70, 1, 3, 5, 2, 8, 0, 0, "c4c4e03baf"),
    (56, 2, 5, 129, 6, 9, 1, 1, "sha256:b3dfd8d4088b8c0af2ee187d5a900b5139d0c07c31a9e0a29ac8e7fd01b84910"),
]

PROGRAM = """import std.crypto.{sha256, hmac_sha256, blake2b, argon2id, hex, CryptoError}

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
    for c in [ARGON2] {
        tag = argon2id(pattern(c[4], 1), pattern(c[5], 2), memory_kib: c[0], passes: c[1], lanes: c[2], size: c[3], secret: pattern(c[6], 3),
            data: pattern(c[7], 4))?
        shown = if c[3] <= 64 then hex(tag) else "sha256:{hex(sha256(tag))}"
        print("argon2id {c[0]} {c[1]} {c[2]} {c[3]} {c[4]} {c[5]} {c[6]} {c[7]} {shown}")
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
    for case in ARGON2:
        lines.append("argon2id " + " ".join(map(str, case)))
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


def record():
    """The ARGON2 table, computed again with the reference libargon2."""
    from _argon2_cffi_bindings import ffi, lib
    for case in ARGON2:
        m, t, p, size = case[:4]
        inputs = [pattern(n, seed) for seed, n in enumerate(case[4:8], 1)]
        out = ffi.new("uint8_t[]", size)
        keep = [ffi.from_buffer(x) if x else ffi.NULL for x in inputs]
        ctx = ffi.new("argon2_context *", dict(
            out=out, outlen=size, pwd=keep[0], pwdlen=len(inputs[0]), salt=keep[1], saltlen=len(inputs[1]),
            secret=keep[2], secretlen=len(inputs[2]), ad=keep[3], adlen=len(inputs[3]), t_cost=t, m_cost=m,
            lanes=p, threads=p, version=0x13, allocate_cbk=ffi.NULL, free_cbk=ffi.NULL, flags=0))
        if lib.argon2_ctx(ctx, lib.Argon2_id) != 0:
            sys.exit(f"libargon2 refused {case[:8]}")
        tag = bytes(out)
        shown = tag.hex() if size <= 64 else "sha256:" + hashlib.sha256(tag).hexdigest()
        print("    (" + ", ".join(map(str, case[:8])) + f', "{shown}"),')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", nargs="?", default="target/debug/fastc")
    parser.add_argument("--goldens", action="store_true")
    parser.add_argument("--record", action="store_true")
    args = parser.parse_args()
    if args.record:
        record()
        return
    compiler = str(Path(args.compiler).resolve())
    source = (PROGRAM.replace("LENGTHS", str(LENGTHS))
              .replace("[KEYS]", "[" + ", ".join(map(str, KEYS)) + "]")
              .replace("[SIZES]", "[" + ", ".join(map(str, SIZES)) + "]")
              .replace("[ARGON2]", "[" + ", ".join("[" + ", ".join(map(str, c[:8])) + "]" for c in ARGON2) + "]"))
    with tempfile.TemporaryDirectory() as root:
        path = Path(root) / "diff.fc"
        path.write_text(source)
        got = subprocess.check_output([compiler, "run", str(path)], text=True, timeout=120).splitlines()
    want = expected()
    wrong = [(w, g) for w, g in zip(want, got) if w != g]
    if len(got) != len(want) or wrong:
        for w, g in wrong[:5]:
            print(f"expected {w}\n     got {g}")
        sys.exit(f"std.crypto differs from its references: {len(wrong)} of {len(want)} lines, {len(got)} printed")
    print(f"std.crypto matches hashlib and libargon2's recorded outputs on {len(want)} cases ({len(ARGON2)} Argon2id)")
    if args.goldens:
        check_goldens(compiler)


if __name__ == "__main__":
    main()
