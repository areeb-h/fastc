#!/usr/bin/env python3
"""Decision controls for nightly-http.py. No build or load generator needed."""
from pathlib import Path
import runpy
import unittest

runner = runpy.run_path(str(Path(__file__).with_name("nightly-http.py")))
PAIRS = runner["PAIRS"]


def response(seconds):
    return {"summary": {"total": seconds, "requestsPerSec": 1000.0, "successRate": 1},
            "statusCodeDistribution": {"200": seconds * 1000}, "errorDistribution": {},
            "latencyPercentiles": {"p50": .001, "p99": .002}}


def metrics(warm=None, measured=None, after=None):
    return runner["cost_metrics"](warm if warm is not None else response(2),
                                  measured if measured is not None else response(10),
                                  {"1:1": 12, "2:2": 10},
                                  after if after is not None else {"1:1": 12, "2:2": 510}, 100)


def comparison(rates, tail=2):
    rows = []
    for rate in rates:
        row = {"base": {"metrics": metrics()}, "candidate": {"metrics": metrics()}}
        row["candidate"]["metrics"].update(rps=rate, p99_ms=tail)
        rows.append(row)
    return runner["compare"](rows)


class HttpControls(unittest.TestCase):
    def test_units(self):
        self.assertEqual(metrics(), {"requests": 10000, "rps": 1000, "p50_ms": 1, "p99_ms": 2,
                                     "cpu_s": 5, "cpu_us_per_request": 500})

    def test_load_integrity(self):
        for key, value in [("statusCodeDistribution", {"200": 9999, "503": 1}),
                           ("statusCodeDistribution", {}), ("statusCodeDistribution", {"200": 9999}),
                           ("errorDistribution", {"timeout": 1}),
                           ("latencyPercentiles", {"p50": .1, "p99": .05}),
                           ("latencyPercentiles", {"p50": 0, "p99": .05}),
                           ("latencyPercentiles", {"p50": .001, "p99": float("inf")})]:
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                metrics(measured={**response(10), key: value})
        with self.assertRaises(ValueError):
            metrics(warm={**response(2), "errorDistribution": {"failed": 1}})
        with self.assertRaises(ValueError):
            metrics(measured=response(4))

    def test_cpu_accounting(self):
        for after in [{"1:1": 12, "2:3": 510}, {"1:1": 12}, {"1:1": 12, "2:2": 15},
                      {"1:1": 11, "2:2": 510}]:
            with self.subTest(after=after), self.assertRaises(ValueError):
                metrics(after=after)

    def test_throughput_direction_and_noise(self):
        for rate, status in [(1000, "pass"), (1100, "pass"), (990, "regression")]:
            self.assertEqual(comparison([rate] * PAIRS)["seconds_per_request"]["status"], status)
        noisy = comparison([1000, 1100, 850] * 5)
        self.assertEqual(runner["overall"](noisy.values()), "inconclusive")
        with self.assertRaises(ValueError):
            comparison([1000] * (PAIRS - 1))

    def test_fast_throughput_cannot_mask_bad_tail_latency(self):
        result = comparison([1200] * PAIRS, tail=2.2)
        self.assertEqual(result["p99_ms"]["status"], "regression")
        self.assertEqual(runner["overall"](result.values()), "regression")

    def test_body_contract(self):
        check = runner["check_body"]
        check("typed", 200, b'{"message":"Hello, World!"}', 7)
        check("orders", 200, b'{"items":3,"id":7,"total_cents":3274}', 7)
        for route, status, body in [("json", 200, b'{"message":"Hello,World!"}'),
                                    ("db", 200, b'{"id":42,"randomNumber":8}'),
                                    ("db", 200, b'{"id":42,"randomNumber":7.0}'),
                                    ("orders", 200, b'{"items":3,"id":7,"total_cents":0}'),
                                    ("plaintext", 503, b"Hello, World!")]:
            with self.subTest(route=route), self.assertRaises(ValueError):
                check(route, status, body, 7)

    def test_cpu_selection(self):
        self.assertEqual(runner["cpus"]("0,2", {0, 1, 2}), [0, 2])
        for invalid in ("0,0", "3", "-1", "0-1", ""):
            with self.assertRaises(ValueError):
                runner["cpus"](invalid, {0, 1, 2})


if __name__ == "__main__":
    unittest.main()
