#!/usr/bin/env python3
"""Compile the real runtime header under supported and forbidden modes."""
import os
import pathlib
import shlex
import subprocess
import tempfile

root = pathlib.Path(__file__).resolve().parents[1]
cc = shlex.split(os.environ.get("CC", "cc"))
with tempfile.TemporaryDirectory() as tmp:
    source = pathlib.Path(tmp) / "probe.c"
    source.write_text('#include "fastc/rt.h"\nint main(void) { return 0; }\n')
    for flags, allowed in [
        (["-O3", "-fno-fast-math"], True),
        (["-O3", "-ffast-math"], False),
        (["-O3", "-ffinite-math-only"], False),
    ]:
        result = subprocess.run(
            cc + ["-std=c11", "-I", str(root / "runtime/include"),
                  "-fsyntax-only", *flags, str(source)],
            capture_output=True, text=True, timeout=30)
        if allowed:
            assert result.returncode == 0, result.stderr
        else:
            assert result.returncode != 0, flags
            assert "Fastc requires nonfinite-aware floating-point compilation" in result.stderr, result.stderr
        print("PASS", " ".join(flags))
