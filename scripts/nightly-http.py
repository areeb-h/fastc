#!/usr/bin/env python3
"""Compare the same direct-only HTTP program on two production compilers.

Linux only. Smoke mode checks the live responses but makes no timing decision.
A measured run uses oha on separate CPUs. Keep JSON evidence on failure too.
"""
import argparse
import contextlib
import hashlib
import http.client
import json
import math
import os
from pathlib import Path
import platform
import runpy
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
gate = runpy.run_path(str(ROOT / "scripts/nightly-regression.py"))
git, checked, build = gate["git"], gate["checked"], gate["build"]
PAIRS = gate["PAIRS"]
BASES = {
    "nightly": gate["BASELINE"],
    "v0.2.9": "b4fd1244f7a1132675b1a45bcbbdd30cc45b67f3",
    "v0.2.7": "dd91a981ca46a4eb02ee8772209f555854de32e7",
}
ENDPOINTS = ("plaintext", "json", "typed", "orders", "db")
ORDER = ('{"id":7,"customer":"ada","items":[{"sku":"SKU-1","qty":2,"price_cents":1250},'
         '{"sku":"SKU-2","qty":1,"price_cents":399},{"sku":"SKU-3","qty":5,'
         '"price_cents":75}],"note":null}')
CONNECTIONS, WARMUP, SECONDS = 128, 2, 10


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def target(name):
    return "/db?id=42" if name == "db" else "/" + name


def check_body(name, status, body, db_value):
    require(status == 200, f"{name}: HTTP {status}")
    if name == "plaintext":
        require(body == b"Hello, World!", "wrong plaintext")
        return
    expected = {"message": "Hello, World!"}
    if name == "orders":
        expected = {"id": 7, "items": 3, "total_cents": 3274}
    if name == "db":
        expected = {"id": 42, "randomNumber": db_value}
    obj = json.loads(body)
    require(obj == expected and all(type(obj[k]) is type(v) for k, v in expected.items()),
            f"{name}: wrong JSON response")


def check_routes(port, db_value):
    # Probe all five routes twice on the same persistent connection.
    with contextlib.closing(http.client.HTTPConnection("127.0.0.1", port, timeout=4)) as client:
        client.connect()
        original = client.sock
        for name in ENDPOINTS * 2:
            if name == "orders":
                client.request("POST", target(name), ORDER, {"Content-Type": "application/json"})
            else:
                client.request("GET", target(name))
            response = client.getresponse()
            require(client.sock is original and not response.will_close, f"{name}: lost keep-alive")
            require(response.length is not None and 0 < response.length <= 4096,
                    f"{name}: missing or invalid response size")
            check_body(name, response.status, response.read(), db_value)


def cpus(value, available):
    items = [int(t) for t in value.split(",")]
    require(len(items) == len(set(items)) and set(items) <= available,
            "choose distinct available CPU numbers, separated by commas")
    return items


def snapshot(pid, workers):
    # Track process identity as well as CPU. A replacement worker invalidates
    # a sample even if the supervisor keeps the listening socket alive.
    try:
        children = Path(f"/proc/{pid}/task/{pid}/children").read_text().split()
    except FileNotFoundError:
        # Some kernels omit CONFIG_CHECKPOINT_RESTORE and the children file.
        children = []
        for path in Path("/proc").glob("[0-9]*/stat"):
            try:
                ppid = path.read_text(errors="replace").rsplit(")", 1)[1].split()[1]
            except (FileNotFoundError, ProcessLookupError, PermissionError):
                continue
            if ppid == str(pid):
                children.append(path.parent.name)
    require(len(children) == workers, "unexpected number of worker processes")
    result = {}
    for member in [str(pid), *children]:
        path = Path("/proc") / member
        fields = (path / "stat").read_text().rsplit(")", 1)[1].split()
        require(fields[0] != "Z", "worker exited")
        result[f"{member}:{fields[19]}"] = int(fields[11]) + int(fields[12])
    return result


def parse_load(raw, duration):
    codes = raw["statusCodeDistribution"]
    require(isinstance(codes, dict) and set(codes) == {"200"} and
            type(codes["200"]) is int and codes["200"] > 0, "expected only HTTP 200")
    require(raw["errorDistribution"] == {}, "transport errors")
    s, lat = raw["summary"], raw["latencyPercentiles"]
    rps, p50, p99, elapsed = s["requestsPerSec"], lat["p50"], lat["p99"], s["total"]
    require(all(type(x) in (int, float) and math.isfinite(x) and x > 0
                for x in [rps, p50, p99, elapsed]) and p99 >= p50, "invalid measurement")
    require(s["successRate"] == 1 and math.isclose(rps * elapsed, codes["200"], abs_tol=0.01),
            "request totals disagree")
    require(duration * .95 <= elapsed <= duration * 1.1, "unexpected load duration")
    return {"requests": codes["200"], "rps": rps, "p50_ms": p50 * 1000, "p99_ms": p99 * 1000}


def cost_metrics(warm, measured, before, after, hz):
    parse_load(warm, WARMUP)
    result = parse_load(measured, SECONDS)
    require(before.keys() == after.keys() and before, "worker changed under load")
    deltas = [after[k] - before[k] for k in before]
    require(all(d >= 0 for d in deltas) and sum(deltas) >= 100, "insufficient CPU timer resolution")
    result["cpu_s"] = sum(deltas) / hz
    result["cpu_us_per_request"] = result["cpu_s"] * 1e6 / result["requests"]
    return result


def compare(samples):
    require(len(samples) == PAIRS, "incomplete pairs")
    metrics = {}
    for label in ("seconds_per_request", "p50_ms", "p99_ms", "cpu_us_per_request"):
        def cost(row):
            # The existing gate treats larger costs as regressions. Invert
            # throughput only, never latency or CPU time per request.
            return 1 / row["rps"] if label == "seconds_per_request" else row[label]
        sides = [[cost(pair[key]["metrics"]) for pair in samples] for key in ("base", "candidate")]
        metrics[label] = gate["verdict"](*sides)
    return metrics


def overall(metrics):
    statuses = [m["status"] for m in metrics]
    if "regression" in statuses:
        return "regression"
    return "pass" if statuses and all(s == "pass" for s in statuses) else "inconclusive"


def load(port, name, clients, duration, cwd, env):
    cmd = ["taskset", "-c", ",".join(map(str, clients)), "oha", "--worker-threads", str(len(clients)),
           "--no-tui", "--output-format", "json", "-w", "-z", f"{duration}s", "-c", str(CONNECTIONS)]
    if name == "orders":
        cmd += ["-m", "POST", "-T", "application/json", "-d", ORDER]
    cmd.append(f"http://127.0.0.1:{port}{target(name)}")
    raw = checked(cmd, cwd, env, timeout=duration + 20).stdout
    data = json.loads(raw)
    # Keep all reports serializable, including rejection evidence.
    json.dumps(data, allow_nan=False)
    return data


@contextlib.contextmanager
def server(binary, cwd, env, cores):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    cmd = ["taskset", "-c", ",".join(map(str, cores)), str(binary)]
    with tempfile.TemporaryFile() as log:
        proc = subprocess.Popen(cmd, cwd=cwd, start_new_session=True, stdout=log, stderr=log,
                                env=dict(env, PORT=str(port), WORKERS=str(len(cores))))
        try:
            deadline = time.monotonic() + 10
            while True:
                require(proc.poll() is None, "HTTP supervisor exited at startup")
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=.25):
                        break
                except OSError:
                    require(time.monotonic() < deadline, "HTTP readiness timeout")
                    time.sleep(.02)
            yield port, proc.pid
            require(proc.poll() is None, "HTTP supervisor exited under load")
        finally:
            if proc.poll() is None:
                proc.terminate()
            try:
                rc = proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
                raise
            log.seek(0)
            evidence = log.read(512)
            require(rc == 0 and not evidence, f"server exit {rc}, output: {evidence!r}")


def sample(row, binary, cwd, env, name, db_value, cores, clients):
    with server(binary, cwd, env, cores) as (port, pid):
        check_routes(port, db_value)
        row["before_checks"] = 2 * len(ENDPOINTS)
        initial = snapshot(pid, len(cores))
        if name is not None:
            row["warmup"] = load(port, name, clients, WARMUP, cwd, env)
            parse_load(row["warmup"], WARMUP)
            row["before"] = snapshot(pid, len(cores))
            row["measured"] = load(port, name, clients, SECONDS, cwd, env)
            row["after"] = snapshot(pid, len(cores))
            row["metrics"] = cost_metrics(row["warmup"], row["measured"], row["before"],
                                          row["after"], os.sysconf("SC_CLK_TCK"))
        check_routes(port, db_value)
        row["after_checks"] = 2 * len(ENDPOINTS)
        require(initial.keys() == snapshot(pid, len(cores)).keys(), "worker replaced during sample")


def run(work, report, save, cores, clients, smoke):
    binaries, envs = {}, {}
    with contextlib.ExitStack() as stack:
        for key in ("base", "candidate"):
            tree = work / key
            rev = report[key]
            checked(["git", "worktree", "add", "--detach", str(tree), rev], ROOT, os.environ)
            stack.callback(checked, ["git", "worktree", "remove", "--force", str(tree)], ROOT, os.environ)
            require(git(tree, "rev-parse", "HEAD") == rev and not git(tree, "status", "--porcelain"),
                    "unexpected worktree contents")
            env = gate["clean_env"](work / (key + "-cache"))
            env.update(CARGO_NET_OFFLINE="true")
            # A rustup override on the original checkout need not apply to a
            # detached worktree in /tmp. Refuse a silent toolchain switch.
            for tool in ("cargo", "rustc", "gcc"):
                version = checked([tool, "--version"], tree, env, 10).stdout.decode().strip()
                require(version == report[tool], f"{tool} changed in {key} worktree")
            envs[key] = env
            compiler = build(tree, work / (key + "-target"), env)
            source = work / "base/bench/http/fastc/app.fc"
            binary = binaries[key] = work / (key + "-app")
            checked([str(compiler), "build", str(source), "-o", str(binary)], source.parent, env)
            report["builds"][key] = {"compiler_sha256": digest(compiler), "app_sha256": digest(binary),
                                     "app_bytes": binary.stat().st_size}
            save()
        maker = work / "base/bench/http/make_db.py"
        db = work / "bench.db"
        checked([sys.executable, str(maker), db.name], work, envs["base"])
        with contextlib.closing(sqlite3.connect(db)) as conn:
            db_value, = conn.execute("SELECT randomNumber FROM world WHERE id = 42").fetchone()
        report.update(source_sha256=digest(source), database_sha256=digest(db),
                      generator_sha256=digest(maker), order_sha256=hashlib.sha256(ORDER.encode()).hexdigest())
        for name in ([None] if smoke else ENDPOINTS):
            case = report["cases"][name or "smoke"] = {"pairs": []}
            for pair in range(1 if smoke else PAIRS):
                order = ["base", "candidate"] if pair % 2 == 0 else ["candidate", "base"]
                row = {"order": order}
                case["pairs"].append(row)
                for key in order:
                    row[key] = {}
                    sample(row[key], binaries[key], work, envs[key], name, db_value, cores, clients)
                    require(digest(db) == report["database_sha256"], "database changed")
                    save()
            if not smoke:
                case["metrics"] = compare(case["pairs"])
                case["status"] = overall(case["metrics"].values())
                print(name, case["status"], {k: round(v["median_ratio"], 4)
                      for k, v in case["metrics"].items()}, flush=True)
                save()
        if smoke:
            print("Live direct HTTP smoke: 20 verified responses per compiler, five routes")
            return "smoke_only"
        return overall(report["cases"].values())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", choices=BASES, default="nightly")
    parser.add_argument("--smoke", action="store_true", help="check both apps without oha or a timing decision")
    parser.add_argument("--server-cpus", help="comma-separated Linux logical CPU numbers, one worker each")
    parser.add_argument("--load-cpus", help="comma-separated logical CPU numbers dedicated to oha")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    baseline = BASES[args.baseline]
    revision = git(ROOT, "rev-parse", "HEAD")
    require(not git(ROOT, "status", "--porcelain"), "use a clean checkout")
    require(platform.system() == "Linux", "Linux with /proc and taskset required")
    available = os.sched_getaffinity(0)
    if not args.smoke and not (args.server_cpus and args.load_cpus):
        parser.error("timing requires explicit --server-cpus and --load-cpus")
    cores = cpus(args.server_cpus or str(min(available)), available)
    clients = cpus(args.load_cpus, available) if args.load_cpus else []
    require(not set(cores).intersection(clients), "server and load CPU sets overlap")
    out = args.output or ROOT / "target/nightly-http" / f"{revision[:12]}-{time.time_ns()}.json"
    out = out.absolute()
    out.parent.mkdir(parents=True, exist_ok=True)
    report = dict(schema="fastc.http.paired.v1", base=baseline, candidate=revision,
                  mode="smoke" if args.smoke else "paired", status="incomplete",
                  platform=platform.platform(), affinity=sorted(available), server_cpus=cores,
                  load_cpus=clients, pairs=0 if args.smoke else PAIRS, builds={}, cases={},
                  ticks_per_second=os.sysconf("SC_CLK_TCK"), started_ns=time.time_ns())
    with out.open("x") as first:
        json.dump(report, first)

    def save():
        with tempfile.NamedTemporaryFile(dir=out.parent, mode="w", delete=False) as tmp:
            json.dump(report, tmp, indent=2, allow_nan=False)
            tmp.write("\n")
        os.replace(tmp.name, out)

    try:
        for tool in ["rustc", "cargo", "gcc"] + ([] if args.smoke else ["oha"]):
            report[tool] = checked([tool, "--version"], ROOT, os.environ, 10).stdout.decode().strip()
        if not args.smoke:
            report.update(connections=CONNECTIONS, warmup_s=WARMUP, measured_s=SECONDS,
                          detection_limit=gate["DETECTION_LIMIT"])
        with tempfile.TemporaryDirectory(prefix="fastc-paired-http-") as tmp:
            report["status"] = run(Path(tmp), report, save, cores, clients, args.smoke)
    except Exception as exc:
        report.update(status="invalid", error=str(exc))
        print(f"Invalid evidence: {exc}", file=sys.stderr)
    finally:
        report["finished_ns"] = time.time_ns()
        save()
    print(f"{report['status']}: {out}")
    return {"smoke_only": 0, "pass": 0, "regression": 1}.get(report["status"], 2)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        print(f"Invalid setup: {exc}", file=sys.stderr)
        sys.exit(2)
