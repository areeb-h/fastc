# Function values against direct calls (ADR 0008's exit check)

Generated 2026-12-18 19:58 UTC by `python3 bench/function_values/run.py --runs 30` at revision 8ad24e0.
Machine: Intel(R) Xeon(R) Processor @ 2.10GHz, 4 CPUs, Linux 6.18.44-fc-v2836, KVM guest.
Pinned to CPU 3; perf counters not available here. One-minute load average during the runs: median 8.6, max 11.6.

Seconds per run (median, 95th percentile), as wall time and as CPU time (user +
system). Ratio: candidate over the baseline run in the same round (median, 5th–95th
percentile). Verdict against 1.20×: met when the 95th percentile is at most 1.20,
missed when the 5th is above it, otherwise inconclusive. On a machine shared with
other work, CPU time is the steadier measure; wall time is the one on a quiet machine.

| Group | CC | Program | Wall median s | Wall p95 s | Wall ratio | Verdict | CPU median s | CPU p95 s | CPU ratio | Verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| kernel | gcc | kernel_direct (baseline) | 0.387 | 0.436 | 1 |  | 0.384 | 0.391 | 1 |  |
| kernel | gcc | kernel_value | 0.390 | 0.424 | 0.997 (0.938–1.044) | met | 0.384 | 0.387 | 0.998 (0.985–1.009) | met |
| kernel | clang | kernel_direct (baseline) | 0.415 | 0.431 | 1 |  | 0.412 | 0.417 | 1 |  |
| kernel | clang | kernel_value | 0.418 | 0.448 | 1.006 (0.977–1.087) | met | 0.412 | 0.419 | 1.000 (0.990–1.018) | met |
| router | gcc | router_match (baseline) | 1.125 | 1.233 | 1 |  | 1.095 | 1.111 | 1 |  |
| router | gcc | router_value | 1.077 | 1.122 | 0.961 (0.881–0.995) | met | 1.049 | 1.059 | 0.961 (0.943–0.970) | met |
| router | gcc | router_table | 0.881 | 0.979 | 0.786 (0.730–0.845) | met | 0.868 | 0.882 | 0.794 (0.776–0.806) | met |
| router | gcc | router_map | 1.128 | 1.214 | 1.003 (0.931–1.051) | met | 1.107 | 1.126 | 1.010 (0.992–1.028) | met |
| router | gcc | router_ints | 1.200 | 1.319 | 1.066 (1.004–1.127) | met | 1.167 | 1.186 | 1.066 (1.056–1.087) | met |
| router | clang | router_match (baseline) | 1.035 | 1.130 | 1 |  | 1.002 | 1.025 | 1 |  |
| router | clang | router_value | 1.092 | 1.152 | 1.054 (0.962–1.099) | met | 1.057 | 1.088 | 1.056 (1.033–1.087) | met |
| router | clang | router_table | 0.976 | 1.041 | 0.943 (0.863–0.994) | met | 0.946 | 0.974 | 0.945 (0.924–0.969) | met |
| router | clang | router_map | 1.082 | 1.142 | 1.048 (0.962–1.094) | met | 1.057 | 1.071 | 1.055 (1.036–1.078) | met |
| router | clang | router_ints | 1.126 | 1.214 | 1.098 (1.016–1.141) | met | 1.105 | 1.122 | 1.102 (1.074–1.127) | met |

Versions:

- gcc: gcc (Ubuntu 13.3.0-6ubuntu2~24.04.1) 13.3.0
- clang: Ubuntu clang version 18.1.3 (1ubuntu1)
- fastc: fastc 0.2.9

Raw samples: `samples.json` beside this file.
