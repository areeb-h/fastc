#!/usr/bin/env python3
"""Linux same-machine, paired baseline/candidate CPU and JSON regression gate.

The v0.2.9 production baseline and its workload sources are immutable. This
is one gate, not release qualification or a proof of no possible regression.
No timing waiver or automatic retry. Exit 0 pass, 1 regression, 2 inconclusive
or invalid evidence. Preserve raw samples even when a case fails.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import signal
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
BASELINE = "9873b0876889016d3ffe4b721f1ea40fd32d3da3"
PAIRS = 15
DETECTION_LIMIT = 1.02
CASES = [
    ("fib", "bench/fib.fc", {}),
    ("loop", "bench/loop.fc", {}),
    ("sieve", "bench/sieve.fc", {}),
    ("errors", "bench/errors.fc", {}),
    ("wordcount", "bench/k7_wordcount.fc", {}),
    ("matmul", "bench/k9_matmul_naive.fc", {}),
    ("json_encode", "bench/json/orders.fc", {"BENCH_MODE": "encode", "BENCH_N": "20000", "BENCH_REPEAT": "10"}),
    ("json_decode", "bench/json/orders.fc", {"BENCH_MODE": "decode", "BENCH_N": "20000", "BENCH_REPEAT": "10"}),
]


def verdict(base, candidate):
    if len(base) != PAIRS or len(candidate) != PAIRS:
        raise ValueError("wrong number of observations")
    if any(not math.isfinite(x) or x <= 0 for x in base + candidate):
        raise ValueError("nonpositive or nonfinite observation")
    ratios = sorted(c / b for b, c in zip(base, candidate))
    # Distribution-free median interval, approximately 96.5% if paired
    # observations are independent. Drift/autocorrelation can invalidate it.
    low, high = ratios[3], ratios[11]
    median = statistics.median(ratios)
    if low > 1:
        status = "regression"
    elif median <= 1 and high <= DETECTION_LIMIT:
        status = "pass"
    else:
        status = "inconclusive"
    return {"status": status, "median_ratio": median, "interval": [low, high],
            "baseline": base, "candidate": candidate, "paired_ratios": ratios}


def controls():
    assert verdict([100] * PAIRS, [100] * PAIRS)["status"] == "pass"
    assert verdict([100] * PAIRS, [101] * PAIRS)["status"] == "regression"
    assert verdict([100] * PAIRS, [99] * PAIRS)["status"] == "pass"
    assert verdict([100] * PAIRS, [98, 100, 104] * 5)["status"] == "inconclusive"
    try:
        verdict([0] * PAIRS, [1] * PAIRS)
    except ValueError:
        pass
    else:
        raise AssertionError("invalid observations accepted")


def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args], text=True).strip()


def clean_env(cache):
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("FASTC_", "BENCH_"))}
    return dict(env, FASTC_CACHE=str(cache), CC="gcc", LC_ALL="C", TZ="UTC")


def checked(cmd, cwd, env, timeout=1800):
    # Kill the entire process group on timeout, including a compiler's
    # child processes or the program launched through GNU time.
    with subprocess.Popen(cmd, cwd=cwd, env=env, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, start_new_session=True) as proc:
        try:
            stdout, stderr = proc.communicate(timeout=timeout)
        except BaseException:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.communicate()
            raise
        if proc.returncode:
            raise RuntimeError(f"{cmd!r} exited {proc.returncode}: {stderr[-4000:]!r}")
        return subprocess.CompletedProcess(cmd, proc.returncode, stdout, stderr)


def measure(binary, cwd, env, usage):
    start = time.monotonic_ns()
    p = checked(["/usr/bin/time", "-o", str(usage), "-f", "%U %S %M", str(binary)],
                cwd, env, timeout=120)
    wall = (time.monotonic_ns() - start) / 1e9
    user, system, rss = usage.read_text().split()
    return {"wall_s": wall, "cpu_s": float(user) + float(system), "rss_kib": int(rss)}, p.stdout, p.stderr


def build(root, target, env):
    e = dict(env, CARGO_TARGET_DIR=str(target))
    checked(["cargo", "build", "--locked", "--release", "-p", "fastc",
             "--no-default-features"], root, e)
    return target / "release/fastc"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    controls()
    if args.self_test:
        print("regression verdict controls passed")
        return 0
    revision = git(ROOT, "rev-parse", "HEAD")
    if git(ROOT, "status", "--porcelain"):
        raise SystemExit("commit or isolate changes before benchmarking a clean tree")
    if platform.system() != "Linux":
        raise SystemExit("Linux GNU time is required")
    out = (args.output or ROOT / "target/nightly-regression" /
           f"{revision[:12]}-{time.time_ns()}.json").resolve()
    out.parent.mkdir(parents=True, exist_ok=True)
    if out.exists():
        raise SystemExit("refusing to overwrite existing evidence")
    record = {"schema": 1, "baseline": BASELINE, "candidate": revision,
              "platform": platform.platform(), "cpu_count": os.cpu_count(),
              "affinity": sorted(os.sched_getaffinity(0)),
              "rustc": subprocess.check_output(["rustc", "-Vv"], text=True),
              "gcc": subprocess.check_output(["gcc", "--version"], text=True),
              "pairs": PAIRS, "detection_limit": DETECTION_LIMIT, "cases": {}}
    def save():
        tmp = out.with_suffix(".tmp")
        tmp.write_text(json.dumps(record, indent=2) + "\n")
        tmp.replace(out)

    # Each invocation creates fresh compiler and Fastc cache directories.
    with tempfile.TemporaryDirectory(prefix="fastc-paired-") as temp:
        work = Path(temp)
        base = work / "baseline"
        try:
            checked(["git", "worktree", "add", "--detach", str(base), BASELINE],
                    ROOT, os.environ)
            env = clean_env(work / "cache")
            compilers = [build(base, work / "rust-base", env),
                         build(ROOT, work / "rust-candidate", env)]
            record["compiler_bytes"] = [p.stat().st_size for p in compilers]
            for name, rel, extra in CASES:
                src = base / rel
                case = {"source": rel, "source_sha256": hashlib.sha256(src.read_bytes()).hexdigest()}
                record["cases"][name] = case
                binaries = [work / (name + "-base"), work / (name + "-candidate")]
                environments = [dict(clean_env(work / f"cache-{i}"), **extra) for i in range(2)]
                for i in range(2):
                    checked([str(compilers[i]), "build", str(src), "-o", str(binaries[i])],
                            src.parent, environments[i])
                case["binary_bytes"] = [b.stat().st_size for b in binaries]
                samples = [[], []]
                case["samples"] = samples
                expected = None
                for pair in range(-1, PAIRS):
                    # One untimed warm-up per binary, then alternating order.
                    for i in ([0, 1] if pair % 2 == 0 else [1, 0]):
                        metrics, stdout, stderr = measure(binaries[i], src.parent, environments[i],
                                                         work / "usage.txt")
                        if expected is None:
                            expected = (stdout, stderr)
                            case["stdout_sha256"] = hashlib.sha256(stdout).hexdigest()
                        if (stdout, stderr) != expected:
                            raise RuntimeError(f"{name}: observable output differs")
                        if pair >= 0:
                            samples[i].append(metrics)
                    save()
                case["metrics"] = {}
                for metric in ("wall_s", "cpu_s", "rss_kib"):
                    values = [[s[metric] for s in runs] for runs in samples]
                    # GNU time CPU has centisecond granularity; zero or
                    # sub-0.1s observations cannot certify CPU equivalence.
                    if metric == "cpu_s" and min(values[0] + values[1]) < 0.1:
                        case["metrics"][metric] = {"status": "inconclusive", "reason": "CPU timer resolution"}
                    else:
                        case["metrics"][metric] = verdict(*values)
                case["status"] = ("regression" if any(x["status"] == "regression" for x in case["metrics"].values())
                                  else "pass" if all(x["status"] == "pass" for x in case["metrics"].values())
                                  else "inconclusive")
                print(name, case["status"], {k: round(v.get("median_ratio", 0), 4)
                      for k, v in case["metrics"].items()}, flush=True)
                save()
        except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
            record["status"] = "invalid"
            record["error"] = str(exc)
            save()
            print(f"Invalid evidence: {exc}; report: {out}")
            return 2
        finally:
            if base.exists():
                subprocess.run(["git", "worktree", "remove", "--force", str(base)],
                               cwd=ROOT, check=False)
    statuses = [case["status"] for case in record["cases"].values()]
    record["status"] = ("regression" if "regression" in statuses else
                        "pass" if len(statuses) == len(CASES) and all(s == "pass" for s in statuses)
                        else "inconclusive")
    save()
    print(f"{record['status']}: {out}")
    return {"pass": 0, "regression": 1, "inconclusive": 2}[record["status"]]


if __name__ == "__main__":
    raise SystemExit(main())
