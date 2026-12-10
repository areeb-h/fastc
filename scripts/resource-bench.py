#!/usr/bin/env python3
"""Linux scalar benchmark; reports measurements without machine-independent claims."""
import argparse
import json
import random
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

def run(args):
    return subprocess.check_output(args, text=True).strip()

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--binary", default="target/release/fastc")
    p.add_argument("--runs", type=int, default=9)
    args = p.parse_args()
    if args.runs < 3:
        p.error("at least three runs required")
    root = Path(__file__).resolve().parent.parent
    source = root / "research/rounding-bench"
    with tempfile.TemporaryDirectory() as tmp:
        fc, c = (str(Path(tmp) / n) for n in ("fastc", "c"))
        start = time.perf_counter()
        subprocess.run([args.binary, "build", str(source / "rounding.fc"), "-o", fc], check=True)
        build = time.perf_counter() - start
        subprocess.run(["gcc", "-O3", str(source / "rounding.c"), "-lm", "-o", c], check=True)
        commands = {"fastc": [fc], "c": [c], "python": ["python3", str(source / "rounding.py")]}
        rust, go = (str(Path(tmp) / n) for n in ("rust", "go"))
        subprocess.run(["rustc", "-C", "opt-level=3", str(source / "rounding.rs"), "-o", rust], check=True)
        subprocess.run(["go", "build", "-o", go, str(source / "rounding.go")], check=True)
        commands.update({"rust": [rust], "go": [go]})
        expected = "-1920912"
        samples = {name: [] for name in commands}
        for cmd in commands.values():
            if run(cmd) != expected:
                raise SystemExit("warmup checksum mismatch")
        rng = random.Random(42)
        for _ in range(args.runs):
            names = list(commands)
            rng.shuffle(names)
            for name in names:
                start = time.perf_counter_ns()
                output = run(commands[name])
                elapsed = time.perf_counter_ns() - start
                if output != expected:
                    raise SystemExit(f"checksum mismatch: {name}")
                samples[name].append(elapsed / 1e6)
        report = {}
        for name, cmd in commands.items():
            rss = Path(tmp) / "rss"
            output = run(["/usr/bin/time", "-f", "%M %U %S", "-o", str(rss), *cmd])
            if output != expected:
                raise SystemExit(f"resource checksum mismatch: {name}")
            peak, user, system = rss.read_text().split()
            report[name] = {"median_ms": statistics.median(samples[name]), "samples_ms": samples[name],
                            "peak_rss_kib": int(peak), "user_seconds": float(user), "system_seconds": float(system)}
        for name, binary in (("fastc", fc), ("c", c), ("rust", rust), ("go", go)):
            report[name]["binary_bytes"] = Path(binary).stat().st_size
            subprocess.run(["strip", binary], check=True)
            report[name]["stripped_bytes"] = Path(binary).stat().st_size
        print(json.dumps({"schema": 1, "kernel": run(["uname", "-sr"]),
                          "gcc": run(["gcc", "--version"]).splitlines()[0],
                          "python": run(["python3", "--version"]),
                          "rust": run(["rustc", "--version"]), "go": run(["go", "version"]),
                          "fastc_build_seconds": build, "results": report}, indent=2))

if __name__ == "__main__":
    main()
