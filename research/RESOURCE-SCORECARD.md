# Fastc performance and resource engineering scorecard

Living record. Updated 2026-12-10. Scope: concurrency/managed-frames.
Update this document after every validated optimization; never replace measured results with estimates.

## Evidence and status

Baseline: research/rounding-bench, 10 million iterations, checksum -1920912.
Ryzen 7 7700X, Ubuntu 24.04 under WSL2, GCC -O3, CPython 3.12.
Hardware counters: perf 6.8.12, nine runs per language, user-space counters.
Earlier randomized timing medians: C 27.105 ms, Fastc 27.115 ms, Python 1634.328 ms.
The following means are from a separate perf experiment. RSS is single-run.

| Metric | C | Fastc | CPython 3.12 |
|---|---:|---:|---:|
| Mean elapsed ms | 26.791 | 26.994 | 1592.5 |
| Task clock ms | 28.86 | 29.01 | 1735.61 |
| Cycles | 151134394 | 151971404 | 8997883641 |
| Instructions | 530147973 | 530162244 | 40885125348 |
| IPC | 3.51 | 3.49 | 4.54 |
| Branches | 40032752 | 40035122 | 7744301673 |
| Branch misses | 2660 | 2853 | 5767255 |
| Cache references | 18229 | 19145 | 23920996 |
| Cache misses | 5619 | 5900 | 835892 |
| Page faults (perf) | 58 | 54 | 1054 |
| Peak RSS KiB | 1640 | 1392 | 10528 |
| Stripped executable bytes | 14472 | 22736 | N/A |

Fastc empty stripped executable: 14544 bytes. Empty C baseline pending.
Fastc compiler: approximately 22 MiB unstripped. Python interpreter approximately 8 MiB, excluding standard library.
Fastc and C depend on libc and the dynamic loader in this workload.
Fastc .text section: 9250 bytes; fmt_plain 2788 bytes, fc_fmt 1902 bytes.

## Engineering scorecard

| Area | Status | Next evidence |
|---|---|---|
| Scalar execution | C parity on rounding only | More scalar workloads |
| Instruction efficiency | C parity on rounding (0.0027% excess) | Disassembly and additional workloads |
| CPU cycles | Near C parity on rounding | Interleaved repeated counters |
| Branch efficiency | Near C parity on rounding | Branch-heavy workloads |
| Memory footprint | Promising single-run RSS | Repeated RSS, allocation counts, peak live heap |
| Binary footprint | Measured, optimizable | Empty C baseline and post-RO1 comparison |
| Runtime dependencies | Minimal on rounding | Feature-specific dependency audit |
| Compilation resources | Pending | Cold/warm build time, compiler CPU/RSS, cache disk size |
| Heap allocation efficiency | Pending | Allocation count, bytes, throughput, peak live heap |
| Ownership overhead | Pending | Retain/release counts, transfer and escape benchmarks |
| Concurrency scalability | Pending | Task memory, spawn/suspend cost, throughput, tail latency |
| SIMD optimization | Pending validation | Scalar/vector assembly and throughput |
| Networking performance | Pending | HTTP throughput, p50/p99 latency, RSS per connection |
| Energy consumption | Pending | Bare-metal energy measurement |
| Startup latency | Pending | Empty and representative programs |
| Deployment footprint | Partial | Static/dynamic artifacts and full dependency closure |

## Resource optimization backlog

| ID | Work | State |
|---|---|---|
| RO1.1 | Single native integer print specialization | Committed 29bebe220d96ba9ed11de1f828ffebf9f0e1729a; validation pending |
| RO1.2 | Boolean and fixed-width integer output | Pending |
| RO1.3 | Allocation-free string output | Pending |
| RO1.4 | Specialized multi-value formatting preserving evaluation and failure semantics | Pending |
| RO2 | Demand-driven runtime initialization | Pending |
| RO3 | Eliminate unused allocation tracking while preserving explicit diagnostics | Pending |
| RO4 | Runtime capability dependency analysis | Pending |
| RO5 | Audit section GC and LTO | Pending |
| RO6 | Whole-program allocation elimination | Pending |
| RO7 | Automatic SIMD specialization | Pending |
| RO8 | CPU-specific optimization with portable fallback | Pending |
| RO9 | Permanent resource regression suite | Pending |

## Validation protocol

- Preserve checksums, safety checks, output and failure semantics; run workspace tests and release validation.
- Compare equivalent workloads and compiler settings; record versions, flags, commit, OS, hardware, warmups, repetitions and variance.
- Record before/after elapsed time, CPU time, counters, peak RSS, binary sections and stripped bytes where applicable.
- Use randomized interleaved runs; investigate regressions rather than treating noisy thresholds as proof.
- Proposed scalar targets: within 5% of optimized C for time and cycles; no unnecessary heap allocations or runtime dependencies; small binaries near equivalent C. These are targets, not guarantees.
- Record cold and cached compilation separately. Measure deployment dependencies separately from compiler installation size.
- WSL2 counters/accounting may be anomalous; confirm hardware and energy results on bare metal. RSS includes shared pages. Python floor/ceil/trunc return integers unlike native floating-point operations; checksum equality does not imply identical intermediate semantics.
- Do not generalize a single scalar benchmark to language-wide performance. Latest CPython comparison remains pending.

## Reproduction

Build the rounding examples with the release Fastc compiler and GCC -O3. Run each executable and Python script, verify checksum, then use /usr/bin/time -v, perf stat -r 9, size, nm -S --size-sort, strip on copies, and ldd. On the recorded WSL installation perf is /usr/lib/linux-tools-6.8.0-155/perf.

## Change log

- 2026-12-10: recorded pre-RO1 rounding baseline and minimal executable size; RO1.1 committed but not yet rebuilt or tested. Next: validate RO1.1 and compare against preserved baseline binaries.

### RO1.1 measured follow-up

Release build succeeded (8.50 s incremental); checksum -1920912. Stripped bytes 22736 -> 14544 (36.03% reduction), C 14472. size text 15132 -> 7300, data 776 -> 736, bss unchanged 144. Generic formatter absent from reported largest symbols. Post-change CPU/RSS pending. Full validation pending: err_records expects named-only construction; identical failure reproduced at pre-RO1 c2a54b4. Pre-RO1 generated oracle passed 4896 comparisons in 613.37 s; golden integration suite 31 passed, 1 failed. Do not attribute this baseline failure to RO1.1. Resolve constructor contract and add targeted tests. Use focused tests during development, full gate at integration/release and after high-risk cross-cutting changes.

### Automated resource checkpoint — 2026-12-10

At 8d44be9, user local WSL2 run (GCC 13.3.0, CPython 3.12.3), nine interleaved samples, all checksums matched. Median ms: Fastc 27.30958, C 27.07054, Python 1576.187445. Peak RSS KiB (single measurement): 1640, 1640, 10560. User seconds: 0.02, 0.02, 1.68. Native binary bytes Fastc/C 17464/15968; stripped 14544/14472. Fastc program build 0.154653295 s; incremental release compiler build 7.94 s. EA14 scalar automation validated. Hardware counters after optimization, repeated RSS, broader workloads and EA15 thresholds remain pending. These results are workload-specific, not universal language rankings.

### Five-language scalar checkpoint — 2026-12-10

User local run at 5feab1a, WSL2, GCC 13.3, Rust 1.100.0, Go 1.26.8, CPython 3.12.3. Nine interleaved samples, matching checksums.

| Language | Median ms | Peak RSS KiB | Binary bytes | Stripped bytes |
|---|---:|---:|---:|---:|
| Fastc | 27.515202 | 1640 | 17464 | 14544 |
| C | 27.399071 | 1632 | 15968 | 14472 |
| Rust | 63.556862 | 2156 | 4504752 | 338520 |
| Go | 17.487878 | 2052 | 2398379 | 1588344 |
| CPython | 1600.900583 | 10588 | n/a | n/a |

Fastc program build 0.228348347 s. Go leads this workload. Investigate actual rounding instruction selection, default target differences, native-target variants, and hardware counters before changing lowering. Default linking differs; RSS is single-run. No general language ranking or post-change certification implied.

### Native-target checkpoint — 2026-12-10

User local WSL2, Ryzen 7 7700X, nine perf repetitions per language, all checksums -1920912. Fastc built using CC wrapper executing gcc -march=native; C gcc -O3 -march=native; Rust opt-level=3 target-cpu=native; Go GOAMD64=v3. No compiler implementation change.

| Language | Mean ms | Cycles | Instructions | Branches | Branch misses | Stripped bytes |
|---|---:|---:|---:|---:|---:|---:|
| Fastc | 17.253 | 90978595 | 130159497 | 10034662 | 2927 | 14544 |
| C | 17.040 | 91180041 | 130147997 | 10032741 | 2737 | 14472 |
| Rust | 18.230 | 91112204 | 105294230 | 1312558 | 4126 | 338096 |
| Go | 17.776 | 91368793 | 190522783 | 10103261 | 9549 | 1580152 |

Fastc and C disassembly shows identical encodings for three vrndscalesd instructions (immediates 09, 0a, 0b); Rust vroundsd and Go roundsd. This proves parity at these instruction sites, not identical whole programs. Timing differences small; linking differs; native binaries may require host CPU features. Preserve portable default. Next: explicit target configuration, cache identity and portability tests, native benchmark automation, broader workloads. Full certification pending.

### Fixed CPU target validation — 2026-12-10

At c2ba05c, dev gate passed (182 Rust tests, 2 ignored, 3 Python API tests), release build passed. Nine perf runs per target, all checksums matched.

| Target | Mean ms | Cycles | Instructions | Branches | Branch misses |
|---|---:|---:|---:|---:|---:|
| portable | 28.373 | 153447659 | 530159502 | 40034697 | 3029 |
| x86-64-v2 | 16.414 | 91108513 | 170159470 | 10034646 | 2861 |
| x86-64-v3 | 16.497 | 90598481 | 130159487 | 10034650 | 2805 |
| x86-64-v4 | 17.007 | 90619501 | 130159478 | 10034651 | 2871 |

CPU1 validated locally for scalar workload. CPU2 cache isolation integration tests, source-size hygiene, target host compatibility and full certification remain pending. v2/v3 timing difference is small; no universal target preference inferred.

### RO3 release tracker checkpoint — 2026-12-10

At 376eb2b, dev gate (182 Rust tests, 2 ignored, API and CPU cache checks), golden harness and release build passed locally. Rounding executable text/data/bss changed from 7300/736/144 to 5283/728/64 bytes; stripped file remains 14544 bytes. Tracker symbols absent from reported largest symbols. Standalone runtime debug-request compatibility and full runtime gate remain unverified; do not mark full certification complete. Next: audit lifecycle callers and preserve explicit tracking contract before further runtime elimination.

## RAA4 scalar lifecycle elimination (e0fa280)

User-measured Linux x86_64 WSL2: dev gate passed (184 Rust tests, 2 ignored; API and CPU cache checks passed), golden passed, release build succeeded. Rounding checksum -1920912. GNU size text/data/bss 2864/632/48 bytes (3544 total); stripped ELF 14464 bytes versus C baseline 14472. nm grep for fc_rt_, fc_heap, heap_fn and tracker returned no matches. Combined sections reduced 77.92% from original 16052 bytes. This establishes symbol elimination for this workload, not universal allocation freedom or speed improvement. Full gate and dedicated dependency regression remain pending.

## Reachability and composite runtime capability checkpoint (3a40d32)

User validation: all 28 debug/release executable configurations passed. Coverage includes empty and scalar programs, recursion, unreachable allocating functions, transitive allocation, tuples, records, nested records, managed-record fallback, optional present/absent values, scalar sums, guarded/range/alternative expression matching, generic formatting and arrays. Development gate at 29947eb passed 184 Rust tests (2 ignored), API and CPU cache checks. Dedicated symbol tests passed at 3a40d32. Full release certification remains pending; no new performance measurements claimed. Statement matching, typed errors, composite comparisons and allocator context isolation remain open.

## Post-elision resource checkpoint (f064f76, 2026-12-10)

User-reported Ryzen 7 7700X / WSL2 Linux 6.18.58.1, GCC 13.3, Rust 1.100.0, Go 1.26.8, CPython 3.12.3. Portable Fastc, 15 randomized runs, all checksums -1920912. Program build 0.120474463 s (cache state uncontrolled).

| Language | Median ms | RSS KiB | Binary bytes | Stripped bytes |
|---|---:|---:|---:|---:|
| Fastc | 27.102764 | 1640 | 16312 | 14464 |
| C | 26.986911 | 1640 | 15968 | 14472 |
| Rust | 63.072246 | 2280 | 4504752 | 338520 |
| Go | 17.545884 | 2052 | 2398379 | 1588344 |
| CPython | 1566.249005 | 10408 | n/a | n/a |

Fastc perf, 15 runs: task-clock 29.56 ms, cycles 152461747, instructions 530152350, IPC 3.48, branches 40033463, branch misses 2771, cache references 19615, cache misses 5811, page faults 58, elapsed 27.472 +/- 0.227 ms. No contemporary C perf counters collected. WSL accounting caveat applies. Fastc median/C ratio 1.0043; no meaningful observed rounding regression. No general performance claim. Development gate 184 Rust tests passed, 2 ignored; 40 executable capability configurations and golden exact passed. Full release certification pending.

## Structural equality checkpoint (c10b868)

Flat scalar record and tuple equality specialization (93fb348) initially caused strict C compilation failures due to unused generated descriptors. Fixes 8e1cc52 and c10b868 mark generated descriptors potentially unused without disabling compiler warnings. User validation: 184 Rust tests passed, 2 ignored; API, CPU cache and 50 runtime capability configurations passed; golden exact passed in 14.13 s. Typed error capability tests also passed. Dedicated floating-point edge tests, comparative equality benchmark, generated assembly inspection and quick/full certification remain pending. No speedup claimed yet.

## Quick gate checkpoint (a21c439)

User-run Linux x86_64 quick gate: 13/13 stages passed in 131 seconds; logs target/gate/run.TgxnRTG4. Native runtime 580 checks, sanitizer runtime 578 checks, GCC and Clang workspace tests, production isolation, API compatibility, hygiene, strict benchmark builds, formatting and collection scaling passed. Exhaustive generated success oracle excluded; failure oracle retained. Median n-to-4n latency ratios: array element/field/local 2.5/2.0/2.1; map element/field/local 3.9/3.1/3.9; nested maps 4.5; string element/field/local 3.0/3.0/3.0. Map-local 4n sample 2971187 us and array-element 4n sample 64094 us warrant tail-latency investigation; cause unverified. Full certification and structural equality performance benchmark pending.
