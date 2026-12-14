"""Runs each program N times (REPS, default 30) per destination and prints the
median and p95 wall time and the median CPU time (user + system). Peak RSS
is measured by rss.c: a child's ru_maxrss here would include this Python
process, which Linux carries across exec."""
import os, subprocess, sys, time, statistics, json, pty

N = int(os.environ.get("REPS", "30"))
B = os.path.dirname(os.path.abspath(__file__))

def run(argv, dest, env=None):
    env = dict(os.environ, **(env or {}))
    if dest == "file":
        f = open(os.path.join(B, "out.bin"), "wb")
        t = time.perf_counter(); p = subprocess.Popen(argv, stdout=f, env=env)
        _, st, ru = os.wait4(p.pid, 0); w = time.perf_counter() - t; f.close()
    elif dest == "null":
        f = open(os.devnull, "wb")
        t = time.perf_counter(); p = subprocess.Popen(argv, stdout=f, env=env)
        _, st, ru = os.wait4(p.pid, 0); w = time.perf_counter() - t; f.close()
    elif dest == "pipe":
        r, wfd = os.pipe()
        t = time.perf_counter()
        p = subprocess.Popen(argv, stdout=wfd, env=env)
        c = subprocess.Popen(["cat"], stdin=r, stdout=subprocess.DEVNULL)
        os.close(wfd); os.close(r)
        _, st, ru = os.wait4(p.pid, 0); c.wait(); w = time.perf_counter() - t
    elif dest == "tty":
        m, s = pty.openpty()
        t = time.perf_counter()
        p = subprocess.Popen(argv, stdout=s, env=env); os.close(s)
        while True:
            try:
                if not os.read(m, 1 << 16): break
            except OSError: break
        _, st, ru = os.wait4(p.pid, 0); w = time.perf_counter() - t; os.close(m)
    elif dest == "stderr-file":
        f = open(os.path.join(B, "err.bin"), "wb")
        t = time.perf_counter(); p = subprocess.Popen(argv, stdout=subprocess.DEVNULL, stderr=f, env=env)
        _, st, ru = os.wait4(p.pid, 0); w = time.perf_counter() - t; f.close()
    assert st == 0, (argv, st)
    return w, ru.ru_utime + ru.ru_stime, ru.ru_maxrss

def bench(name, argv, dest, env=None):
    run(argv, dest, env)  # warm
    ws, cs, rss = [], [], 0
    for _ in range(N):
        w, c, r = run(argv, dest, env); ws.append(w); cs.append(c); rss = max(rss, r)
    ws.sort()
    p95 = ws[min(len(ws) - 1, int(round(0.95 * (len(ws) - 1))))]
    row = dict(name=name, dest=dest, median=statistics.median(ws), p95=p95, cpu=statistics.median(cs), n=N)
    print(f"{name:32} {dest:12} median {row['median']:.3f}s  p95 {p95:.3f}s  cpu {row['cpu']:.3f}s", flush=True)
    return row

if __name__ == "__main__":
    spec = json.load(open(sys.argv[1]))
    rows = [bench(s["name"], s["argv"], d, s.get("env")) for s in spec for d in s["dests"]]
    json.dump(rows, open(sys.argv[2], "w"), indent=1)
