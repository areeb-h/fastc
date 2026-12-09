#!/usr/bin/env python3
"""Compare explicit whole-program and experimental partitioned builds on Linux."""
import argparse
import json
import os
from pathlib import Path
import statistics
import time
import subprocess
import tempfile

parser = argparse.ArgumentParser()
parser.add_argument("--distributed-edits", action="store_true")
parser.add_argument("--group", type=int, choices=range(1, 65), default=None)
parser.add_argument("--partitioned-only", action="store_true")
parser.add_argument("--modules", type=int, choices=(11, 51, 101, 201), nargs="+", default=[11, 51, 101, 201])
parser.add_argument("--output", type=Path, default=Path("target/partition-cache-results.json"))
parser.add_argument("--functions", type=int, choices=(1, 16, 64), default=1)
args = parser.parse_args()
repo = Path(__file__).resolve().parents[1]
subprocess.run(["cargo", "build", "--release", "-p", "fastc"], cwd=repo, check=True)
fastc = repo / "target/release/fastc"
env = {k: v for k, v in os.environ.items() if not k.startswith("FASTC_")}
env["FASTC_STRICT"] = "1"
if args.group is not None:
    env["FASTC_PARTITION_GROUP"] = str(args.group)
if os.environ.get("FASTC_TIMING_FILE"):
    timing = Path(os.environ["FASTC_TIMING_FILE"]).resolve()
    timing.parent.mkdir(parents=True, exist_ok=True)
    env["FASTC_TIMING_FILE"] = str(timing)
out = args.output.resolve()
out.parent.mkdir(parents=True, exist_ok=True)
results = []
for n in (m-1 for m in args.modules):
    for partitioned in ((True,) if args.partitioned_only else (False, True)):
        with tempfile.TemporaryDirectory(prefix="fastc-partition-bench-") as tmp:
            root = Path(tmp)
            env["FASTC_CACHE"] = str(root / "cache")
            def module_source(value):
                if args.functions == 1:
                    return f"export fn value() -> int = {value}\n"
                helpers = "".join(f"fn step{j}(x: int) -> int = x + {j+1}\n"
                                  for j in range(args.functions-1))
                bindings = "x0 = " + str(value) + "\n"
                bindings += "".join(f"x{j+1} = step{j}(x{j})\n"
                                    for j in range(args.functions-1))
                return helpers + "export fn value() -> int {\n" + bindings + f"return x{args.functions-1}\n}}\n"
            for i in range(n):
                (root / f"m{i}.fc").write_text(module_source(i))
            imports = "".join(f"import m{i}\n" for i in range(n))
            # Bound expression depth independently of project size.
            groups = [" + ".join(f"m{i}.value()" for i in range(start, min(start+10, n)))
                      for start in range(0, n, 10)]
            bindings = "".join(f"part{i} = {group}\n" for i, group in enumerate(groups))
            body = " + ".join(f"part{i}" for i in range(len(groups)))
            (root / "main.fc").write_text(imports + "fn main() {\n" + bindings
                                         + f"print({body})\n}}\n")
            app = root / "app"
            cmd = [str(fastc), "build-modules", str(root), "main.fc", "-o", str(app)]
            if partitioned:
                cmd.append("--partitioned")
            expected = n * (n - 1) // 2 + n * args.functions * (args.functions - 1) // 2
            def build():
                offset = timing.stat().st_size if env.get("FASTC_TIMING_FILE") and timing.exists() else 0
                metrics = root / "metrics"
                start = time.perf_counter_ns()
                subprocess.run(["/usr/bin/time", "-f", "%e %U %S %M", "-o", str(metrics),
                                *cmd], env=env, cwd=repo, check=True)
                elapsed = (time.perf_counter_ns() - start) / 1e9
                assert subprocess.check_output([app]) == f"{expected}\n".encode()
                _, user, system, rss = map(float, metrics.read_text().split())
                sample = dict(wall_s=elapsed, cpu_s=user+system, peak_rss_kib=rss)
                if env.get("FASTC_TIMING_FILE"):
                    with timing.open() as trace:
                        trace.seek(offset)
                        phases = {}
                        for line in trace:
                            _, phase, us = line.strip().split("\t")
                            phases[phase] = phases.get(phase, 0) + int(us)
                    if partitioned and "partition_graph_load" not in phases:
                        raise RuntimeError("missing partition graph timing")
                    sample["phases_us"] = phases
                return sample
            def objects():
                return len(list((root / "cache/partition-object-v1").glob("*/artifact")))
            subprocess.run([str(fastc), "check-modules", str(root), "main.fc"],
                           env=env, cwd=repo, check=True)
            cold_samples = []
            for trial in range(3):
                env["FASTC_CACHE"] = str(root / f"cold-{trial}")
                cold_samples.append(build())
            env["FASTC_CACHE"] = str(root / "cache")
            cold = build()
            cold_samples.append(cold)
            before = objects()
            warm = [build() for _ in range(5)]
            edits = []
            edit_modules = []
            values = list(range(n))
            for i in range(1, 6):
                index = (i-1)*(n-1)//4 if args.distributed_edits else 0
                edit_modules.append(index)
                values[index] += 1
                (root / f"m{index}.fc").write_text(module_source(values[index]))
                expected += 1
                edits.append(build())
            after = objects()
            if partitioned:
                average = (n*args.functions + 1 + n)//(n+1)
                group = args.group or (1 if n+1 <= 16 else 8 if average <= 2 else 4 if average <= 8 else 2)
                expected_units = (n+group)//group
                assert before == expected_units and after == before+5, (before, after)
            result = dict(modules=n+1, strategy="partitioned" if partitioned else "whole",
                          cold=cold, cold_samples=cold_samples, warm=warm, edits=edits, objects_before=before,
                          objects_after=after, edit_modules=edit_modules, binary_bytes=app.stat().st_size)
            results.append(result)
            out.write_text(
                json.dumps(dict(cc=env.get("CC", "cc"), functions_per_module=args.functions, partition_group=args.group, results=results), indent=2))
            print(n+1, result["strategy"], "cold", statistics.median(x["wall_s"] for x in cold_samples),
                  "warm", statistics.median(x["wall_s"] for x in warm),
                  "edit", statistics.median(x["wall_s"] for x in edits), flush=True)
out.write_text(json.dumps(dict(cc=env.get("CC", "cc"), functions_per_module=args.functions, partition_group=args.group, results=results), indent=2))
print(out)
