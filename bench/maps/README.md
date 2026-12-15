# Map benchmark: fastc maps and Rust's std HashMap

What a map costs in memory and time, by size. `maps.fc` and `rust/` do the
same work; Rust's `HashMap` hashes with SipHash-1-3, as fastc's maps do
(ADR 0003). Rust's map isn't ordered and fastc's keeps insertion order
(ADR 0013), so this compares costs, not equal designs.

| `BENCH_MODE` | Work |
|---|---|
| `keys` | make the 32 shared keys only: the baseline the others subtract |
| `small` | `BENCH_N` maps (default 100,000) of `BENCH_K` entries, `{str: int}`, keys shared (`Rc<str>` in Rust), held in an array |
| `ints` | one `{int: int}` of `BENCH_N` entries |
| `strs` | one `{str: int}` of `BENCH_N` distinct keys |

Each mode builds its maps, keeps them alive, looks every entry up once
and prints a checksum; the runner refuses to report a row where the two
programs disagree.

Run from the repository root:

```bash
python3 bench/maps/run.py            # --runs 5 --n 100000 --big 1000000
```

It writes `results.md`: peak RSS and wall time (medians), and fastc's
allocations, bytes allocated and peak live bytes from an
`FC_RESOURCE_METRICS` build. Per-map figures subtract the `keys` run and
divide by the number of maps. The analysis is in
`docs/performance/2026-12-15-maps.md`.
