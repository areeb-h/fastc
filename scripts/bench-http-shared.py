"""Check actual TCP replies from four processes sharing a Linux listener.

The request fixture sleeps 100 ms. Report observed admission distribution,
without assuming that the OS schedules all workers within a given interval.
"""
import os
import signal
import socket
import statistics
import subprocess
import sys
import time
from contextlib import ExitStack

REQUEST = (b"POST /wait HTTP/1.1\r\nHost: localhost\r\nContent-Length: 3\r\n"
           b"Connection: close\r\n\r\n100")
REPLY = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\n606"
BUSY = (b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 1\r\n"
        b"Content-Length: 0\r\nConnection: close\r\n\r\n")


def batch(address, size):
    start = time.monotonic_ns()
    with ExitStack() as stack:
        clients = []
        for _ in range(size):
            c = stack.enter_context(socket.create_connection(address, timeout=3))
            c.sendall(REQUEST)
            clients.append(c)
        served = 0
        for c in clients:
            data = bytearray()
            while True:
                try:
                    part = c.recv(256)
                except ConnectionResetError:
                    # A worker may close after sending 503 with unread input.
                    assert data == BUSY
                    break
                if not part:
                    break
                data.extend(part)
                assert len(data) <= max(len(REPLY), len(BUSY))
            assert data in (REPLY, BUSY)
            served += data == REPLY
    return served, (time.monotonic_ns() - start) / 1e6


def stop(worker):
    # A signal sent immediately before epoll_wait can miss the wait.
    for _ in range(10):
        if worker.poll() is None:
            worker.send_signal(signal.SIGUSR1)
        try:
            output = worker.communicate(timeout=0.3)[0]
        except subprocess.TimeoutExpired:
            continue
        assert worker.returncode == 0
        served, busy, peak, cpu = output.strip().split()
        return int(served), int(busy), int(peak), float(cpu)
    raise TimeoutError("worker did not drain")


def main(binary):
    workers = []
    rounds = 20
    with socket.socket() as server:
        server.bind(("127.0.0.1", 0))
        server.listen(128)
        server.setblocking(False)
        marker = os.memfd_create("fastc-http-capacity")
        try:
            for _ in range(4):
                fds = (server.fileno(), marker)
                p = subprocess.Popen([binary, "http-worker", *map(str, fds)], pass_fds=fds,
                                     stdout=subprocess.PIPE, text=True)
                workers.append(p)
                assert p.stdout.readline().strip() == "READY"
            total = served = 0
            for n in (48, 64, 80):
                results = [batch(server.getsockname(), n) for _ in range(rounds)]
                ok = sum(row[0] for row in results)
                total += n * rounds
                served += ok
                median = statistics.median(row[1] for row in results)
                print(f"Shared TCP workers=4 limit=16 requests={n} rounds={rounds} "
                      f"ok={ok} busy={n*rounds-ok} median_batch_ms={median:.3f}", flush=True)
            stats = [stop(p) for p in workers]
            assert sum(row[0] for row in stats) == served > 0
            assert sum(row[1] for row in stats) == total - served
            print("Peak sleeping handlers per worker", [row[2] for row in stats])
        finally:
            os.close(marker)
            for p in workers:
                if p.poll() is None:
                    p.kill()
                p.wait()


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run with Python assertions enabled")
    main(sys.argv[1])
