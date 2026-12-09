#!/usr/bin/env python3
"""Deferred local research harness; no production compiler integration."""
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
def run(args, **kw):
    return subprocess.run([str(x) for x in args], cwd=ROOT, check=True, **kw)

def main():
    run(["cargo","build","--release","-p","fastc"])
    env = {k:v for k,v in os.environ.items() if not k.startswith("FASTC_")}
    # Pin the exact classifier source reviewed for the borrowed view.
    import hashlib
    source = ROOT/"research/selfhost-scanner/scanner.fc"
    if hashlib.sha1(b"blob " + str(len(source.read_bytes())).encode() + b"\0" + source.read_bytes()).hexdigest() != EXPECTED:
        raise RuntimeError("scanner changed: review borrowed view contract first")
    with tempfile.TemporaryDirectory(prefix="fastc-abi-") as tmp:
        out = Path(tmp)
        with (out/"scanner.generated.c").open("wb") as dest:
            run([ROOT/"target/release/fastc","explain-c",source],env=env,stdout=dest)
        objects = []
        for src in [HERE/"bridge.c", *sorted((ROOT/"runtime/src").glob("*.c"))]:
            obj = out/(src.stem+".o")
            run([os.environ.get("CC","cc"),"-std=gnu11","-O3","-Wall","-Wextra","-Werror",
                 "-I",ROOT/"runtime/include","-I",out,"-c",src,"-o",obj])
            objects.append(obj)
        run(["ar","rcs",out/"libabi.a",*objects])
        run(["rustc","--edition=2021","-O",HERE/"driver.rs","-L",out,"-l","static=abi","-l","m","-o",out/"driver"])
        run([out/"driver"])

EXPECTED = "3629e9d18d4196703fc1a853c613144dd056ca0f"
if __name__ == "__main__":
    main()
