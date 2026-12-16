# Runs each program given 5 times; prints the best wall time and the
# lowest peak RSS (ru_maxrss from wait4), and the first run's output.
import os, sys, time, subprocess
def run(cmd):
    t = time.perf_counter()
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE)
    _, status, ru = os.wait4(p.pid, 0)
    dt = time.perf_counter() - t
    out = p.stdout.read().decode().strip()
    return dt, ru.ru_maxrss, out
for cmd in sys.argv[1:]:
    rs = [run([cmd]) for _ in range(5)]
    best = min(r[0] for r in rs); rss = min(r[1] for r in rs)
    print(f"{cmd:24s} best {best:.3f}s  peak RSS {rss/1024:.1f} MB  [{rs[0][2]}]  all: {' '.join(f'{r[0]:.3f}' for r in rs)}")
