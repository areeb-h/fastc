#!/usr/bin/env python3
"""Build the actual compiler-generated export, then compare against Rust."""
import os
from pathlib import Path
import subprocess
import tempfile
ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
def run(args, **kw):
    subprocess.run([str(a) for a in args], cwd=ROOT, check=True, **kw)
def main():
    run(["cargo","build","--release","-p","fastc"])
    with tempfile.TemporaryDirectory(prefix="fastc-export-") as tmp:
        out = Path(tmp)
        c = out/"export.c"
        with c.open("wb") as dest:
            run([ROOT/"target/release/fastc","export-classifier",
                 ROOT/"research/selfhost-scanner/scanner.fc","keyword"],stdout=dest)
        objs=[]
        for i,src in enumerate([c,*sorted((ROOT/"runtime/src").glob("*.c"))]):
            obj=out/f"{i}.o"
            run([os.environ.get("CC","cc"),"-std=gnu11","-O3","-Wall","-Wextra","-Werror",
                 "-I",ROOT/"runtime/include","-c",src,"-o",obj])
            objs.append(obj)
        run(["ar","rcs",out/"libexport.a",*objs])
        run(["rustc","--edition=2021","-O",HERE/"generated_driver.rs","-L",out,
             "-l","static=export","-l","m","-o",out/"driver"])
        run([out/"driver"])
if __name__=="__main__":
    main()
