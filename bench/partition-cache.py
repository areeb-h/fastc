#!/usr/bin/env python3
"""Compare explicit whole-program and experimental partitioned builds on Linux."""
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[1]
subprocess.run(["cargo", "build", "--release", "-p", "fastc"], cwd=repo, check=True)
fastc = repo / "target/release/fastc"
env = {k: v for k, v in os.environ.items() if not k.startswith("FASTC_")}
env["FASTC_STRICT"] = "1"
results = []
for n in (10, 50, 100, 200):
    for partitioned in (False, True):
        with tempfile.TemporaryDirectory(prefix="fastc-partition-bench-") as tmp:
            root = Path(tmp)
            env["FASTC_CACHE"] = str(root / "cache")
            for i in range(n):
                (root / f"m{i}.fc").write_text(f"export fn value() -> int = {i}\n")
            imports = "".join(f"import m{i}\n" for i in range(n))
            body = " + ".join(f"m{i}.value()" for i in range(n))
            (root / "main.fc").write_text(imports + f"fn main() {{ print({body}) }}\n")
            app = root / "app"
            cmd = [str(fastc), "build-modules", str(root), "main.fc", "-o", str(app)]
            if partitioned:
                cmd.append("--partitioned")
            expected = n * (n - 1) // 2
            def build():
                metrics = root / "metrics"
                subprocess.run(["/usr/bin/time", "-f", "%e %U %S %M", "-o", str(metrics),
                                *cmd], env=env, cwd=repo, check=True)
                assert subprocess.check_output([app]) == f"{expected}\n".encode()
                wall, user, system, rss = map(float, metrics.read_text().split())
                return dict(wall_s=wall, cpu_s=user+system, peak_rss_kib=rss)
            def objects():
                return len(list((root / "cache/partition-object-v1").glob("*/artifact")))
            cold = build()
            before = objects()
            warm = [build() for _ in range(5)]
            edits = []
            for i in range(1, 6):
                (root / "m0.fc").write_text(f"export fn value() -> int = {i}\n")
                expected += 1
                edits.append(build())
            after = objects()
            if partitioned:
                assert before == n+1 and after == before+5, (before, after)
            result = dict(modules=n+1, strategy="partitioned" if partitioned else "whole",
                          cold=cold, warm=warm, edits=edits, objects_before=before,
                          objects_after=after, binary_bytes=app.stat().st_size)
            results.append(result)
            print(n+1, result["strategy"], "cold", cold["wall_s"],
                  "warm", statistics.median(x["wall_s"] for x in warm),
                  "edit", statistics.median(x["wall_s"] for x in edits), flush=True)
out = repo / "target/partition-cache-results.json"
out.write_text(json.dumps(dict(cc=env.get("CC", "cc"), results=results), indent=2))
print(out)
