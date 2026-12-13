# Resource baseline, 2026-12-13 (RI0)

The first record from `bench/resources.py` (ADR 0059 section 2), taken on
the working tree that became the RI0 commit (base `2edca67`), with
`python3 bench/resources.py --runs 7`.

- **Machine:** AMD Ryzen 7 7700X, Linux 6.18.58.1 under WSL2; GCC 13.3.0.
- **Profiles:** canonical (no optional optimizations) and auto (the
  default build).
- **Counts** (allocations to clones) come from a build with
  `-DFC_RESOURCE_METRICS`. They are deterministic: each was taken twice
  and the two runs agreed, as the script requires. They count what the
  runtime's allocator `fc_heap` was asked to do, at requested sizes.
  Memory that C libraries allocate for themselves (SQLite's) isn't
  counted, and neither are short string slices copied by design.
  "Clones" are copy-on-write copies of arrays and maps.
- **Times, RSS, faults and instructions** come from uninstrumented
  builds: the median of 7 runs, with the spread (max − min over the
  median) beside it. They are informal measurements on a noisy machine.
  Programs that run for a few milliseconds spread widely, and no
  comparison here is a claim beyond this machine.
- **Energy:** not recorded. This machine exposes no RAPL zones.

| Workload | Profile | Allocations | Bytes allocated | Peak live bytes | Retains | Releases | Clones | Median ms | Spread | Peak RSS KiB | Minor faults | Instructions | Binary bytes |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| fib | canonical | 0 | 0 | 0 | 0 | 0 | 0 | 41.8 | 2.5% | 1640 | 75 | 1259595239 | 15912 |
| fib | auto | 0 | 0 | 0 | 0 | 0 | 0 | 42.0 | 3.5% | 1640 | 75 | 1259595331 | 15912 |
| loop | canonical | 0 | 0 | 0 | 0 | 0 | 0 | 326.4 | 3.4% | 1640 | 75 | 7200168407 | 15872 |
| loop | auto | 0 | 0 | 0 | 0 | 0 | 0 | 329.1 | 1.5% | 1640 | 75 | 7200168455 | 15872 |
| sieve | canonical | 2 | 20000057 | 20000057 | 0 | 1 | 0 | 28.0 | 4.9% | 22100 | 85 | 297970645 | 26312 |
| sieve | auto | 2 | 20000057 | 20000057 | 0 | 1 | 0 | 28.3 | 7.1% | 22100 | 84 | 297970652 | 26312 |
| errors | canonical | 200002 | 11486081 | 11486081 | 1000000 | 1200001 | 0 | 49.1 | 3.2% | 15312 | 3844 | 1127794373 | 30816 |
| errors | auto | 200002 | 11486081 | 11486081 | 1000000 | 1200001 | 0 | 48.7 | 3.5% | 15312 | 3845 | 1127794339 | 30816 |
| k1_dot | canonical | 4 | 100000112 | 100000112 | 0 | 2 | 0 | 83.7 | 8.4% | 99920 | 122 | 1925211631 | 26336 |
| k1_dot | auto | 0 | 0 | 0 | 0 | 2 | 0 | 0.6 | 34.3% | 1648 | 74 | 291705 | 26376 |
| k2_mandelbrot | canonical | 0 | 0 | 0 | 0 | 0 | 0 | 73.4 | 21.9% | 1640 | 75 | 766367760 | 16400 |
| k2_mandelbrot | auto | 0 | 0 | 0 | 0 | 0 | 0 | 73.5 | 7.5% | 1640 | 75 | 766367765 | 16400 |
| k3_basel | canonical | 1 | 60 | 60 | 0 | 1 | 0 | 86.4 | 1.4% | 1776 | 77 | 900186046 | 26416 |
| k3_basel | auto | 1 | 60 | 60 | 0 | 1 | 0 | 85.7 | 2.7% | 1776 | 77 | 900186059 | 26416 |
| k4_allpairs | canonical | 2 | 32824 | 32824 | 0 | 1 | 0 | 9.4 | 15.7% | 1776 | 83 | 297090492 | 26288 |
| k4_allpairs | auto | 2 | 32824 | 32824 | 0 | 1 | 0 | 0.6 | 27.7% | 1776 | 89 | 689441 | 30624 |
| k5_montecarlo | canonical | 0 | 0 | 0 | 0 | 0 | 0 | 251.0 | 2.6% | 1640 | 74 | 3700168152 | 15872 |
| k5_montecarlo | auto | 0 | 0 | 0 | 0 | 0 | 0 | 251.4 | 3.1% | 1640 | 75 | 3700168186 | 15872 |
| k7_wordcount | canonical | 5000014 | 230100967 | 983336 | 10001 | 5010002 | 0 | 254.6 | 5.2% | 2560 | 323 | 4678899821 | 43872 |
| k7_wordcount | auto | 5000014 | 230100967 | 983336 | 10001 | 5010002 | 0 | 255.8 | 5.0% | 2560 | 323 | 4679581876 | 43872 |
| k9_matmul_naive | canonical | 7 | 6291678 | 6291678 | 0 | 4 | 0 | 352.1 | 11.3% | 8924 | 2411 | 1632478330 | 35136 |
| k9_matmul_naive | auto | 7 | 6291678 | 6291678 | 0 | 4 | 0 | 341.4 | 10.1% | 8924 | 2410 | 1632478294 | 35136 |
| arr_element | canonical | 4 | 16777400 | 16777400 | 0 | 3 | 0 | 4.1 | 31.5% | 18128 | 881 | 32239463 | 26320 |
| arr_element | auto | 4 | 16777400 | 16777400 | 0 | 3 | 0 | 3.5 | 21.2% | 18128 | 881 | 32239410 | 26320 |
| arr_field | canonical | 2 | 16000056 | 16000056 | 1 | 2 | 0 | 2.1 | 59.8% | 17744 | 79 | 24184364 | 35080 |
| arr_field | auto | 2 | 16000056 | 16000056 | 1 | 2 | 0 | 2.1 | 130.6% | 17744 | 80 | 24184367 | 35080 |
| arr_local | canonical | 2 | 16000056 | 16000056 | 0 | 1 | 0 | 2.0 | 17.5% | 18004 | 82 | 14182365 | 26264 |
| arr_local | auto | 2 | 16000056 | 16000056 | 0 | 1 | 0 | 2.0 | 27.9% | 18000 | 81 | 14182364 | 26264 |
| map_element | canonical | 65 | 10486040 | 8389144 | 0 | 5 | 0 | 9.0 | 12.2% | 8780 | 2167 | 71615416 | 39464 |
| map_element | auto | 65 | 10486040 | 8389144 | 0 | 5 | 0 | 8.9 | 17.3% | 8780 | 2168 | 71611162 | 39464 |
| map_field | canonical | 200016 | 11977048 | 4436201 | 50001 | 250002 | 0 | 12.2 | 3.4% | 6112 | 1373 | 197040358 | 43952 |
| map_field | auto | 200016 | 11977048 | 4436201 | 50001 | 250002 | 0 | 12.4 | 4.9% | 6112 | 1373 | 197048987 | 43952 |
| map_local | canonical | 18 | 10485808 | 8388720 | 0 | 1 | 0 | 10.7 | 8.9% | 10852 | 1458 | 150229325 | 39584 |
| map_local | auto | 18 | 10485808 | 8388720 | 0 | 1 | 0 | 10.7 | 16.7% | 10848 | 1459 | 150195649 | 39584 |
| map_of_maps | canonical | 1107 | 8201968 | 6569008 | 0 | 101 | 0 | 14.5 | 11.5% | 7924 | 1711 | 218909573 | 39680 |
| map_of_maps | auto | 1107 | 8201968 | 6569008 | 0 | 101 | 0 | 14.4 | 4.5% | 7924 | 1710 | 219971948 | 39680 |
| str_element | canonical | 2 | 7864433 | 7864433 | 2 | 4 | 0 | 8.5 | 3.0% | 5836 | 1098 | 162280408 | 26552 |
| str_element | auto | 2 | 7864433 | 7864433 | 2 | 4 | 0 | 8.6 | 3.5% | 5836 | 1098 | 162280445 | 26552 |
| str_field | canonical | 1 | 7864361 | 7864361 | 1 | 2 | 0 | 8.1 | 8.2% | 5824 | 1097 | 154278366 | 17648 |
| str_field | auto | 1 | 7864361 | 7864361 | 1 | 2 | 0 | 8.0 | 15.6% | 5824 | 1097 | 154278366 | 17648 |
| str_local | canonical | 1 | 7864361 | 7864361 | 1 | 2 | 0 | 8.1 | 8.5% | 5828 | 1098 | 154278319 | 17648 |
| str_local | auto | 1 | 7864361 | 7864361 | 1 | 2 | 0 | 8.2 | 12.5% | 5824 | 1098 | 154278365 | 17648 |
| record_pipeline | canonical | 82 | 54709048 | 4727800 | 0 | 41 | 0 | 10.7 | 5.7% | 4976 | 6199 | 71282612 | 26352 |
| record_pipeline | auto | 82 | 54709048 | 4727800 | 0 | 41 | 0 | 10.7 | 17.3% | 4976 | 6198 | 71282614 | 26352 |

An empty program takes a median of 0.50 ms to start and exit (200 runs)
and is 15,608 bytes.

std.http (`bench/http/fastc/logged.fc`, one worker), held at 5,000
requests per second for 5 s:

| Access log | Answered | Server CPU | Requests per CPU-second |
|---|---:|---:|---:|
| On, JSON to `/dev/null` | 24,996 | 0.95 s | 26,312 |
| Off | 24,996 | 0.92 s | 27,170 |

Server CPU is read from `/proc` in clock ticks of 10 ms, so each figure
is within about 1%. That is one run each, not evidence about the access
log's 5% target, which `bench/http/log_overhead.sh` measures.

## What it shows

- The optimized profile changes counts only where a pass engages:
  `k1_dot` goes from 4 allocations (100 MB) to none, and its peak RSS
  from 99,920 KiB to 1,648 KiB. Everywhere else the two profiles make
  the same allocations, retains and clones.
- `record_pipeline` (ADR 0059's RI1 example) makes 82 allocations: two
  temporary arrays on each of 20 passes, plus the source array, each
  array a header and a data block. RI1's exit check is that the
  temporaries go. (Historical: since ADR 0067's RI1, 2026-12-14, the
  auto profile makes 2.)
- `k7_wordcount` makes 5,000,014 allocations, about one per word, and
  `errors` does 1,000,000 retains and makes 200,002 allocations for
  values that fail: the largest remaining per-element costs, and
  candidates for ADR 0059's later items (escape analysis, small inline
  strings, reference-count elision).
- `map_field` retains once per insertion through a record field
  (50,001 retains), which a borrowed field access would avoid.
