# Function values against direct calls (ADR 0008's exit check)

Generated 2026-12-18 18:44 UTC by `python3 bench/function_values/run.py --runs 30` at revision 10ec997.
Machine: Intel(R) Xeon(R) Processor @ 2.10GHz, 4 CPUs, Linux 6.18.44-fc-v2836, KVM guest.
Pinned to CPU 3; perf counters not available here. One-minute load average during the runs: median 16.3, max 17.2.

Seconds per run (median, 95th percentile), as wall time and as CPU time (user +
system). Ratio: candidate over the baseline run in the same round (median, 5th–95th
percentile). Verdict against 1.20×: met when the 95th percentile is at most 1.20,
missed when the 5th is above it, otherwise inconclusive. On a machine shared with
other work, CPU time is the steadier measure; wall time is the one on a quiet machine.

| Group | CC | Program | Wall median s | Wall p95 s | Wall ratio | Verdict | CPU median s | CPU p95 s | CPU ratio | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| kernel | gcc | kernel_direct (baseline) | 0.422 | 0.439 | 1 |  | 0.383 | 0.389 | 1 |  |
| kernel | gcc | kernel_value | 0.418 | 0.450 | 0.990 (0.922–1.103) | met | 0.382 | 0.386 | 0.997 (0.966–1.038) | met |
| kernel | clang | kernel_direct (baseline) | 0.439 | 0.473 | 1 |  | 0.408 | 0.416 | 1 |  |
| kernel | clang | kernel_value | 0.440 | 0.473 | 0.994 (0.954–1.037) | met | 0.403 | 0.413 | 0.995 (0.961–1.039) | met |
| router | gcc | router_match (baseline) | 1.216 | 1.379 | 1 |  | 1.089 | 1.230 | 1 |  |
| router | gcc | router_value | 1.154 | 1.319 | 0.957 (0.900–1.062) | met | 1.048 | 1.188 | 0.963 (0.937–1.015) | met |
| router | gcc | router_table | 0.955 | 1.085 | 0.780 (0.712–0.873) | met | 0.859 | 0.993 | 0.797 (0.755–0.843) | met |
| router | gcc | router_map | 1.216 | 1.392 | 1.020 (0.907–1.094) | met | 1.109 | 1.281 | 1.027 (0.965–1.125) | met |
| router | gcc | router_ints | 1.294 | 1.486 | 1.072 (0.989–1.169) | met | 1.167 | 1.312 | 1.070 (1.028–1.110) | met |
| router | clang | router_match (baseline) | 1.077 | 1.123 | 1 |  | 0.979 | 1.010 | 1 |  |
| router | clang | router_value | 1.128 | 1.193 | 1.045 (0.985–1.151) | met | 1.051 | 1.067 | 1.056 (1.018–1.119) | met |
| router | clang | router_table | 0.985 | 1.059 | 0.933 (0.865–1.016) | met | 0.928 | 0.948 | 0.944 (0.897–1.012) | met |
| router | clang | router_map | 1.116 | 1.185 | 1.049 (0.965–1.131) | met | 1.042 | 1.066 | 1.060 (1.019–1.122) | met |
| router | clang | router_ints | 1.194 | 1.260 | 1.109 (1.033–1.231) | inconclusive | 1.098 | 1.115 | 1.111 (1.068–1.197) | met |

Versions:

- gcc: gcc (Ubuntu 13.3.0-6ubuntu2~24.04.1) 13.3.0
- clang: Ubuntu clang version 18.1.3 (1ubuntu1)
- fastc: fastc 0.2.9

Raw samples: `samples.json` beside this file.
