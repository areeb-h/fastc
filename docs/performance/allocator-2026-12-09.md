# Allocator comparison — 2026-12-09

Developer-reported measurements at `87ed7df`, Linux x86_64 WSL2 6.18.58.1. THP enabled and defrag both madvise. Thirty interleaved runs per size and advice mode, 240 successful output checks. Wall time includes diagnostic wrapper overhead. P95 uses nearest rank.

| Elements | Huge median ms | Ordinary median ms | Huge P95 ms | Ordinary P95 ms | Huge max ms | Ordinary max ms |
|---:|---:|---:|---:|---:|---:|---:|
| 1000000 | 5.4115 | 6.9715 | 7.058 | 11.258 | 8.757 | 19.128 |
| 2000000 | 6.449 | 11.070 | 8.429 | 14.856 | 12.513 | 15.683 |
| 4000000 | 8.758 | 19.5005 | 22.823 | 27.861 | 27.270 | 28.569 |
| 8000000 | 14.686 | 32.558 | 41.740 | 42.681 | 78.138 | 50.568 |

Retain existing production advice pending broader evidence. Synchronous compaction is a plausible but unproven contributor to spikes. No global kernel settings should be modified by the compiler. The growth gate remains unchanged and unresolved; a wall-clock ratio alone cannot establish algorithmic complexity. Next investigate deterministic work accounting and separate latency regression reporting. Raw log remains developer-local at target/allocator-comparison.log. No cross-platform or tail-latency guarantee follows from this experiment.
