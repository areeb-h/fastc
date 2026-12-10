#!/usr/bin/env python3
"""Exercise real compiler cache entries with distinct CPU policies."""
import os
import platform
import subprocess
import tempfile
from pathlib import Path

def main():
    if platform.machine() not in ("x86_64", "AMD64"):
        print("CPU cache test skipped: not x86-64")
        return
    compiler = Path("target/debug/fastc").resolve()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        source = root / "main.fc"
        source.write_text("fn main() { print(42) }\n")
        cache = root / "cache"
        env = dict(os.environ, FASTC_CACHE=str(cache))
        def run(target):
            return subprocess.run([str(compiler), "run", str(source)],
                                  env=dict(env, FASTC_TARGET_CPU=target),
                                  capture_output=True, text=True)
        def entries():
            return set((cache / "bin-v9").glob("*/manifest"))
        first = run("portable")
        assert first.returncode == 0 and first.stdout.strip() == "42", first.stderr
        before = entries()
        assert len(before) == 1, before
        # Only execute v2 on a host advertising its required features.
        flags = Path("/proc/cpuinfo")
        required = {"cx16", "lahf_lm", "popcnt", "pni", "ssse3", "sse4_1", "sse4_2"}
        supported = flags.exists() and any(
            required <= set(line.split(":", 1)[1].split())
            for line in flags.read_text().splitlines() if line.startswith("flags")
        )
        if supported:
            second = run("x86-64-v2")
            assert second.returncode == 0 and second.stdout.strip() == "42", second.stderr
            after = entries()
            assert len(after - before) == 1 and before <= after
            for target in ("portable", "x86-64-v2"):
                result = run(target)
                assert result.returncode == 0 and result.stdout.strip() == "42", result.stderr
                assert entries() == after
        else:
            print("v2 execution skipped: host features not verified")
        before = entries()
        invalid = run("-ffast-math")
        assert invalid.returncode == 2 and "FASTC_TARGET_CPU" in invalid.stderr
        assert entries() == before
        print("CPU cache policy checks passed")

if __name__ == "__main__":
    main()
