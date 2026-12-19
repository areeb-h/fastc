# Generic code against code written out by hand (ADR 0058's exit check)

Generated 2026-12-19 05:30 UTC by `python3 bench/generics/run.py --runs 15 --n 200` at revision 6568562 (with uncommitted compiler changes).
Machine: Intel(R) Xeon(R) Processor @ 2.30GHz, 4 CPUs, Linux 6.18.44-fc-v3140, KVM guest. One-minute load average at the end: 16.6.

200 types, each one instantiation of `Box[T]`, `boxed`, `count_of` and `total` (800 copies); both programs print 61500.

| Program | Source bytes | Generated C bytes |
|---|---|---|
| generic | 34413 | 1050843 |
| by_hand | 87573 | 1027073 |

Wall seconds (median); ratio: generic over by hand in the same round (median, 5th–95th
percentile). Verdict against 1.5×: met when the 95th percentile is at most 1.5,
missed when the 5th is above it, otherwise inconclusive.

| Measure | Generic s | By hand s | Ratio | Verdict |
|---|---|---|---|---|
| check | 0.020 | 0.026 | 0.682 (0.473–1.474) | met |
| explain-c | 0.027 | 0.031 | 0.850 (0.669–1.094) | met |
| build gcc | 8.295 | 8.296 | 1.013 (0.830–1.378) | met |
| build clang | 5.460 | 5.168 | 1.014 (0.808–1.243) | met |

Versions:

- gcc: gcc (Ubuntu 13.3.0-6ubuntu2~24.04.1) 13.3.0
- clang: Ubuntu clang version 18.1.3 (1ubuntu1)
- fastc: fastc 0.2.10

Raw samples: `samples.json` beside this file.
