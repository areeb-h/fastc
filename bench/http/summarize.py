"""Reads one oha JSON report from stdin; prints `rps p50_ms p99_ms non2xx`."""
import json
import sys

r = json.load(sys.stdin)
s = r["summary"]
lat = r["latencyPercentiles"]
codes = r.get("statusCodeDistribution", {})
bad = sum(n for code, n in codes.items() if not code.startswith("2"))
errors = sum(r.get("errorDistribution", {}).values())
print(f'{s["requestsPerSec"]:.0f} {lat["p50"] * 1000:.3f} {lat["p99"] * 1000:.3f} {bad + errors}')
