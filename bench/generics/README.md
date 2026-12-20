# Generic code against code written out by hand (ADR 0058's exit check)

ADR 0058 asks for "compile time of a program with 200 instantiations
measured against the same program written out by hand", to bound what
copying each generic function and type per set of type arguments costs.
ADR 0119 fixed the bound, before measuring, at 1.5×.

`gen.py OUT_DIR [N]` writes the two programs (N = 200 by default):

| Program | What it is |
|---|---|
| `generic.fc` | N record types `T0` … `T{N-1}`, each with a `weight` function (one name shared by N types, ADR 0058 section 4a), each used with the generic type `Box[T]` and the generic functions `boxed`, `count_of` (constraint `Eq`) and `total` (the user interface `Sized`): one instantiation of each per type, 4 × N copies |
| `by_hand.fc` | the same program with every copy written out: `Box_i`, `boxed_i`, `count_of_i` and `total_i` for each type |

Both print the same total, which `run.py` checks before timing.

Run from the repository root (needs cargo, gcc and clang):

```bash
python3 bench/generics/run.py            # --runs 10 --n 200 --cc gcc,clang
```

Each round times, for each program, in an order alternated each round:
`fastc check` (best of 5), `fastc explain-c` (the front end, the copies,
lowering and the C emitter; best of 5), and `fastc build` with an empty
cache under each C compiler (the release profile), once. A round gives
the generic program's wall time over the hand-written one's.

Verdict against 1.5×: **met** when the 95th percentile of the round
ratios is at most 1.5, **missed** when the 5th is above it, otherwise
**inconclusive**. `results.md` and `samples.json` go to `--out-dir`
(default: this directory). Analysis: `docs/performance/2026-12-19-generic-instantiations.md`.
