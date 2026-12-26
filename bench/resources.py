#!/usr/bin/env python3
"""RI0 (ADR 0059 section 2): what each benchmark costs, not just how long it takes.

For every workload, in the canonical (plain) and auto (optimized) profiles:

- from uninstrumented builds, over --runs runs: wall time, user and system
  CPU, peak RSS, minor and major page faults, context switches;
- from a build with FC_RESOURCE_METRICS, run twice and required to agree:
  allocations, resizes, frees, bytes allocated, peak live bytes, retains,
  releases (references released; releases of NULL, such as a moved
  local's, are null_releases) and copy-on-write clones of arrays and maps;
- the executable's size;
- instructions, cycles and cache misses where `perf stat` is allowed, and
  energy where RAPL is readable. Otherwise the record says unavailable.

Also the time to start and exit an empty program, and, with `oha`,
std.http requests per CPU-second at a fixed request rate.

Writes runs.jsonl (one JSON line per run) and summary.json under
target/resources/<revision>-<time>/, and prints the summary as a table.

Usage: python3 bench/resources.py [--runs N] [--counts-only] [--no-http]
                                  [--only name,name]
"""
import argparse
import glob
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KERNELS = ["fib", "loop", "sieve", "errors", "k1_dot", "k2_mandelbrot", "k3_basel",
           "k4_allpairs", "k5_montecarlo", "k7_wordcount", "k9_matmul_naive"]
PROFILES = ("canonical", "auto")
COUNTERS = ("allocations", "resizes", "frees", "bytes_allocated", "peak_live_bytes",
            "retains", "releases", "null_releases", "array_clones", "map_clones")
REPORT = "fastc_resources "
HTTP_PORT = 18080
# Linux keeps a process's peak RSS across exec, and Python starts children
# with vfork, so a child measured from Python reports Python's own peak.
# This helper forks the program from a process of its own size, as
# /usr/bin/time does, and writes the child's rusage and wall time.
MEASURE_C = r"""
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
int main(int argc, char **argv) {
    if (argc < 3) return 2;
    struct timespec a, b;
    clock_gettime(CLOCK_MONOTONIC, &a);
    pid_t pid = fork();
    if (pid < 0) return 2;
    if (pid == 0) { execv(argv[2], argv + 2); _exit(127); }
    int status;
    struct rusage u;
    if (wait4(pid, &status, 0, &u) != pid) return 2;
    clock_gettime(CLOCK_MONOTONIC, &b);
    FILE *f = fopen(argv[1], "w");
    if (!f) return 2;
    fprintf(f, "%lld %ld.%06ld %ld.%06ld %ld %ld %ld %ld %ld\n",
            (long long)(b.tv_sec - a.tv_sec) * 1000000000LL + (b.tv_nsec - a.tv_nsec),
            (long)u.ru_utime.tv_sec, (long)u.ru_utime.tv_usec,
            (long)u.ru_stime.tv_sec, (long)u.ru_stime.tv_usec,
            u.ru_maxrss, u.ru_minflt, u.ru_majflt, u.ru_nvcsw, u.ru_nivcsw);
    fclose(f);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
}
"""
MEASURE = None
# Growth programs that copy their array each time round without O7 and O8,
# as the canonical profile does: they run with this `n` instead of theirs.
SMALLER = {"param_owned": 20000, "field_moved": 20000, "argument_owned": 20000}


def workloads():
    """[(name, source, working directory)]: the kernels, the collection
    growth programs and bench/resources/."""
    found = [(k, ROOT / "bench" / f"{k}.fc", ROOT / "bench") for k in KERNELS]
    for pattern in ("tests/growth/*.fc", "bench/resources/*.fc"):
        for path in sorted(ROOT.glob(pattern)):
            found.append((path.stem, path, ROOT))
    return found


def clean_env():
    return {k: v for k, v in os.environ.items() if not k.startswith("FASTC_")}


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True).stdout.strip()


def build(compiler, source, out, profile, cache, cc):
    env = dict(clean_env(), FASTC_OPT_PROFILE=profile, FASTC_CACHE=str(cache), CC=cc)
    done = subprocess.run([str(compiler), "build", str(source), "-o", str(out)], env=env,
                          capture_output=True, text=True)
    if done.returncode != 0:
        raise SystemExit(f"building {source} ({profile}) failed:\n{done.stderr}")


def measured(cmd, cwd, env):
    """Runs cmd once through MEASURE: (stdout, stderr, record)."""
    with tempfile.NamedTemporaryFile() as usage:
        done = subprocess.run([str(MEASURE), usage.name, *cmd], cwd=cwd, env=env, capture_output=True)
        stderr = done.stderr.decode(errors="replace")
        if done.returncode != 0:
            raise SystemExit(f"{cmd[0]} exited {done.returncode}:\n{stderr[-2000:]}")
        fields = Path(usage.name).read_text().split()
    wall, user, system, rss, minor, major, voluntary, involuntary = fields
    return done.stdout, stderr, {
        "wall_ms": int(wall) / 1e6, "user_s": float(user), "system_s": float(system),
        "peak_rss_kib": int(rss), "minor_faults": int(minor), "major_faults": int(major),
        "voluntary_switches": int(voluntary), "involuntary_switches": int(involuntary),
    }


def counts(stderr, name):
    lines = [l for l in stderr.splitlines() if l.startswith(REPORT)]
    if not lines:
        raise SystemExit(f"{name}: the metered build wrote no `{REPORT.strip()}` line")
    record = json.loads(lines[-1][len(REPORT):])
    if set(record) != set(COUNTERS):
        raise SystemExit(f"{name}: unexpected counters {sorted(record)}")
    return record


def find_perf():
    """The first perf whose `perf stat` counts user-space instructions:
    on WSL, /usr/bin/perf is a stub and the working one is under
    /usr/lib/linux-tools-*."""
    reason = "perf is not installed"
    for candidate in [shutil.which("perf"), *sorted(glob.glob("/usr/lib/linux-tools-*/perf"))]:
        if not candidate:
            continue
        probe = subprocess.run([candidate, "stat", "-x,", "-e", "instructions:u", "true"],
                               capture_output=True, text=True)
        if probe.returncode == 0 and "instructions" in probe.stderr:
            return candidate, None
        reason = f"{candidate}: perf stat failed"
    return None, reason


def perf_counts(perf, cmd, cwd, env):
    done = subprocess.run([perf, "stat", "-x,", "-e", "instructions:u,cycles:u,cache-misses:u",
                           "--", *cmd], cwd=cwd, env=env, capture_output=True, text=True)
    values = {}
    for line in done.stderr.splitlines():
        fields = line.split(",")
        if len(fields) > 2 and fields[0].isdigit():
            values[fields[2].split(":")[0].replace("-", "_")] = int(fields[0])
    return values or {"unavailable": "perf stat printed no counts"}


def energy_note():
    zones = glob.glob("/sys/class/powercap/intel-rapl:*/energy_uj")
    readable = [z for z in zones if os.access(z, os.R_OK)]
    return None if readable else ("no RAPL zones" if not zones else "RAPL is not readable")


def startup(compiler, out, cache, cc, runs):
    source = out / "empty.fc"
    source.write_text("fn main() {\n}\n")
    binary = out / "empty"
    build(compiler, source, binary, "auto", cache, cc)
    env = clean_env()
    samples = sorted(measured([str(binary)], out, env)[2]["wall_ms"] for _ in range(runs))
    return {"runs": runs, "median_ms": statistics.median(samples), "min_ms": samples[0],
            "binary_bytes": binary.stat().st_size}


def cpu_seconds(pid):
    """User and system CPU of pid and its live descendants: `serve` runs
    its workers as child processes."""
    total, pending = 0, [pid]
    while pending:
        current = pending.pop()
        try:
            fields = Path(f"/proc/{current}/stat").read_text().rsplit(")", 1)[1].split()
            total += int(fields[11]) + int(fields[12])
            for task in Path(f"/proc/{current}/task").iterdir():
                pending += [int(c) for c in (task / "children").read_text().split()]
        except FileNotFoundError:
            continue
    return total / os.sysconf("SC_CLK_TCK")


def http(compiler, out, cache, cc, rate, seconds):
    """std.http at a fixed request rate: requests answered per CPU-second
    of the server, with the access log on (to /dev/null) and off."""
    oha = shutil.which("oha")
    if not oha:
        return {"unavailable": "oha is not installed"}
    binary = out / "logged"
    build(compiler, ROOT / "bench/http/fastc/logged.fc", binary, "auto", cache, cc)
    url = f"http://127.0.0.1:{HTTP_PORT}/plaintext"
    results = {}
    for setting, extra in (("access_log_on", {"FASTC_LOG_FORMAT": "json"}),
                           ("access_log_off", {"FASTC_LOG": "std.http=warn"})):
        env = dict(clean_env(), PORT=str(HTTP_PORT), WORKERS="1", **extra)
        server = subprocess.Popen([str(binary)], env=env, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL)
        try:
            for _ in range(100):
                if subprocess.run(["curl", "-fs", url], capture_output=True).returncode == 0:
                    break
                time.sleep(0.05)
            else:
                raise SystemExit("the HTTP benchmark server didn't start")
            before = cpu_seconds(server.pid)
            load = subprocess.run([oha, "--no-tui", "--output-format", "json", "-q", str(rate),
                                   "-z", f"{seconds}s", "-c", "16", url],
                                  capture_output=True, text=True, check=True)
            cpu = cpu_seconds(server.pid) - before
        finally:
            server.terminate()
            server.wait()
        summary = json.loads(load.stdout)
        answered = sum(n for code, n in summary["statusCodeDistribution"].items() if code == "200")
        results[setting] = {"rate": rate, "seconds": seconds, "answered": answered,
                            "server_cpu_s": round(cpu, 3),
                            "requests_per_cpu_second": round(answered / cpu) if cpu else None}
    return results


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("--runs", type=int, default=5, help="timed runs per workload and profile")
    p.add_argument("--counts-only", action="store_true", help="only the deterministic counters")
    p.add_argument("--no-http", action="store_true")
    p.add_argument("--only", default="", help="comma-separated workload names")
    args = p.parse_args()
    if args.runs < 3 and not args.counts_only:
        p.error("timings need at least three runs")
    chosen = [w for w in workloads() if not args.only or w[0] in args.only.split(",")]
    if not chosen:
        p.error("no workload matches --only")

    subprocess.run(["cargo", "build", "--release", "--quiet", "-p", "fastc"], cwd=ROOT,
                   env=clean_env(), check=True)
    compiler = ROOT / "target/release/fastc"
    revision = git("rev-parse", "--short", "HEAD")
    out = ROOT / "target/resources" / f"{revision}-{time.strftime('%Y%m%dT%H%M%S')}"
    out.mkdir(parents=True)
    cc = shutil.which(os.environ.get("CC", "cc")) or "cc"
    global MEASURE
    MEASURE = out / "measure"
    (out / "measure.c").write_text(MEASURE_C)
    subprocess.run([cc, "-O2", "-o", str(MEASURE), str(out / "measure.c")], check=True)
    metered_cc = out / "metered-cc"
    metered_cc.write_text(f'#!/bin/sh\nexec "{cc}" -DFC_RESOURCE_METRICS "$@"\n')
    metered_cc.chmod(0o755)
    plain_cache, metered_cache = out / "cache", out / "cache-metered"
    perf, perf_missing = (None, "not run: --counts-only") if args.counts_only else find_perf()
    machine = {
        "revision": revision, "dirty": bool(git("status", "--porcelain", "--untracked-files=no")),
        "platform": platform.platform(), "cpu": platform.processor() or platform.machine(),
        "cc": subprocess.run([cc, "--version"], capture_output=True, text=True).stdout.splitlines()[0],
        "runs": args.runs, "perf": perf_missing or "available",
        "energy": energy_note() or "available",
    }
    summary = {"machine": machine, "workloads": {}}
    runs_file = (out / "runs.jsonl").open("w")
    env = clean_env()

    for name, source, cwd in chosen:
        entry = summary["workloads"][name] = {}
        if name in SMALLER:
            text, changed = re.subn(r"(?m)^    n = \d+$", f"    n = {SMALLER[name]}", source.read_text())
            if changed != 1:
                raise SystemExit(f"{source}: no single line `    n = <number>`")
            source = out / source.name
            source.write_text(text)
        outputs = {}
        for profile in PROFILES:
            plain, metered = out / f"{name}-{profile}", out / f"{name}-{profile}-metered"
            build(compiler, source, plain, profile, plain_cache, cc)
            build(compiler, source, metered, profile, metered_cache, str(metered_cc))
            first_out, first_err, _ = measured([str(metered)], cwd, env)
            second_out, second_err, _ = measured([str(metered)], cwd, env)
            first, second = counts(first_err, name), counts(second_err, name)
            if first != second or first_out != second_out:
                raise SystemExit(f"{name} ({profile}): two metered runs disagree: {first} {second}")
            outputs[profile] = first_out
            entry[profile] = {"binary_bytes": plain.stat().st_size, **first}
            runs_file.write(json.dumps({"workload": name, "profile": profile, "kind": "counts",
                                        **first}) + "\n")
        if outputs["canonical"] != outputs["auto"]:
            raise SystemExit(f"{name}: canonical and auto print different output")
        if not args.counts_only:
            samples = {profile: [] for profile in PROFILES}
            for i in range(args.runs):
                for profile in PROFILES if i % 2 == 0 else PROFILES[::-1]:
                    stdout, _, record = measured([str(out / f"{name}-{profile}")], cwd, env)
                    if stdout != outputs[profile]:
                        raise SystemExit(f"{name} ({profile}): output changed between runs")
                    samples[profile].append(record)
                    runs_file.write(json.dumps({"workload": name, "profile": profile,
                                                "kind": "timed", "run": i, **record}) + "\n")
            for profile in PROFILES:
                records = samples[profile]
                walls = [r["wall_ms"] for r in records]
                entry[profile].update({
                    "median_wall_ms": round(statistics.median(walls), 3),
                    "spread_pct": round((max(walls) - min(walls)) / statistics.median(walls) * 100, 1),
                    **{f"median_{k}": statistics.median(r[k] for r in records)
                       for k in ("user_s", "system_s", "peak_rss_kib", "minor_faults", "major_faults")},
                })
                if perf:
                    entry[profile]["perf"] = perf_counts(perf, [str(out / f"{name}-{profile}")], cwd, env)
        print(f"{name:18} " + "  ".join(
            f"{profile}: {entry[profile]['allocations']} allocs, {entry[profile]['retains']} retains, "
            f"{entry[profile]['array_clones'] + entry[profile]['map_clones']} clones"
            + (f", {entry[profile]['median_wall_ms']} ms" if not args.counts_only else "")
            for profile in PROFILES), flush=True)

    if not args.counts_only:
        summary["startup"] = startup(compiler, out, plain_cache, cc, 200)
        print(f"empty program: median {summary['startup']['median_ms']:.3f} ms to start and exit, "
              f"{summary['startup']['binary_bytes']} bytes")
        if not args.no_http:
            summary["http"] = http(compiler, out, plain_cache, cc, rate=5000, seconds=5)
            print("http:", json.dumps(summary["http"]))
    runs_file.close()
    (out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(f"perf: {machine['perf']}; energy: {machine['energy']}")
    print(out / "summary.json")


if __name__ == "__main__":
    sys.exit(main())
