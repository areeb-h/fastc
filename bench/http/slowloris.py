#!/usr/bin/env python3
"""ADR 0068's slowloris check. Opens N connections, each sending a partial
request head and then one more byte every 0.5 s, while a normal client
asks /plaintext every 0.5 s. Prints one line of `key=value` results:
how many normal requests were answered with 200, the slowest, how many
slow connections the server had closed when the trickling stopped, and
how many 12 s later, past std.http's 10 s stall timeout.

Usage: slowloris.py PORT CONNECTIONS SECONDS"""
import socket
import sys
import time


def normal_request(port):
    """Seconds to a 200 answer on a new connection, or None."""
    start = time.monotonic()
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=2) as c:
            c.settimeout(2)
            c.sendall(b"GET /plaintext HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            head = c.recv(4096).split(b"\r\n", 1)[0]
    except OSError:
        return None
    return time.monotonic() - start if b" 200 " in head + b" " else None


def closed_by_server(s):
    try:
        return s.recv(1) == b""
    except BlockingIOError:
        return False
    except OSError:
        return True


def main():
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    port, n, secs = int(sys.argv[1]), int(sys.argv[2]), float(sys.argv[3])
    slow = []
    for _ in range(n):
        s = socket.create_connection(("127.0.0.1", port))
        s.sendall(b"GET /plaintext HTTP/1.1\r\nHost: x\r\nX-Slow: ")
        s.setblocking(False)
        slow.append(s)
    answered = failed = 0
    slowest = 0.0
    end = time.monotonic() + secs
    while time.monotonic() < end:
        for s in slow:
            try:
                s.send(b"x")
            except OSError:
                pass
        took = normal_request(port)
        if took is None:
            failed += 1
        else:
            answered += 1
            slowest = max(slowest, took)
        time.sleep(0.5)
    closed = sum(closed_by_server(s) for s in slow)
    time.sleep(12)
    closed_later = sum(closed_by_server(s) for s in slow)
    for s in slow:
        s.close()
    print(f"slow={n} answered={answered} failed={failed} slowest_ms={slowest * 1000:.1f} closed={closed} closed_after_stopping={closed_later}")


if __name__ == "__main__":
    main()
