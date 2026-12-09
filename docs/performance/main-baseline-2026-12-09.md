# Certified main baseline — 2026-12-09

Measured revision `fdd486001f71fefdd144349ac8e94482bff32306`; remote main verified identical before this documentation commit. Full gate passed at `0a65824` (12/12, 1121s); only certification documentation changed before benchmark. Developer-reported medians from `python3 bench/fastc-only.py`.

| Workload | Automatic ms | Canonical ms | Speedup |
|---|---:|---:|---:|
| fib | 41.181 | 41.031 | 0.996 |
| loop | 317.621 | 315.410 | 0.993 |
| sieve | 29.664 | 29.824 | 1.005 |
| errors | 47.482 | 47.266 | 0.995 |
| k1_dot | 0.814 | 104.396 | 128.278 |
| k2_mandelbrot | 71.716 | 72.128 | 1.006 |
| k3_basel | 86.769 | 86.950 | 1.002 |
| k4_allpairs | 0.795 | 9.499 | 11.956 |
| k5_montecarlo | 238.304 | 237.552 | 0.997 |
| k7_wordcount | 238.810 | 238.065 | 0.997 |
| k9_matmul_naive | 329.492 | 330.449 | 1.003 |

Raw local report: `target/fastc-only/fdd486001f71fefdd144349ac8e94482bff32306/1796838957159273388/results.json`. Raw samples and host metadata have not been imported or independently inspected. Wall time includes process startup; this is an internal automatic/canonical comparison, not a cross-language benchmark. No fresh CPU or RSS claims. Nine non-symbolic benchmark medians differ by less than 1%; statistical equivalence is not established. Preserve this revision as the reference for subsequent module and compiler infrastructure work.
