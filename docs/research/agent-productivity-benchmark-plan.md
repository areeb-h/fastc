# Agent productivity benchmark: Fastc, Rattle and Rust (plan)

- **Status:** Plan, 2026-12-21. Nothing here has been run; no result
  below is a measurement.
- **Question:** given the same tasks, the same AI agent and the same time,
  in which language does the agent produce a working, tested, fast and
  safe program soonest, and with the fewest defects that get past it?
- **Why:** Rattle (`anthropics/rattle`, research preview, 2026-12-17) is
  pitched at code written by AI agents. Fastc's case is the same
  audience with a different trade: checked safety without proofs, a
  batteries-included std library and agent tooling. That claim needs a
  measurement, not an argument.
- **Related:** ADR 0128 (contracts, proposed), `bench/` (runtime
  benchmarks against C, Rust and Go), `docs/research/agent-development.md`.

## What is compared

| Arm | Language and setting | What the agent gets |
|---|---|---|
| F | Fastc, current release | The installed compiler, `fastc agent`, recipes, `fastc docs`, `fastc check --json-v1`, `fastc test` |
| F+K | Fastc with contracts (only once ADR 0128 K1 and K2 exist) | As F, plus the contracts guide |
| R-u | Rattle, unproved builds (`rattle build --unproved`, its Rust dialect allowed) | Its two skills (`skills/rattle`, `skills/antt`) and its guide |
| R-p | Rattle, verified builds (every obligation proved) | As R-u |
| B | Rust stable, std plus crates from a fixed allowlist | `cargo`, `clippy`, the crates' docs offline |

Rust is the baseline both languages are measured against. R-u and R-p
are reported separately: they answer different questions (Rattle as a
language, and Rattle's proofs).

## Tasks

Each task has a written specification, a hidden test suite the agent
never sees, a reference solution in each language (to check that the
task is possible and to measure speed), and a fuzz or property harness
where it applies. Specifications name behaviour, not Fastc or Rattle
features.

| # | Task | What it exercises | Expected to favour |
|---|---|---|---|
| T1 | A JSON REST service: accounts, transfers, validation, signed-cookie auth, SQLite | HTTP, JSON, SQL, errors, auth | Fastc (std library) |
| T2 | A log aggregator CLI: parse 1 GB of mixed logs, group and report | Strings, files, maps, speed | Neutral |
| T3 | A parallel numeric kernel: a 2-D stencil, the same answer at every thread count | Arrays, loops, parallelism, floats | Neutral |
| T4 | A bounded ring buffer and a binary search with stated rules (no out-of-bounds, no overflow, sorted output) | Contracts, bounds | Rattle (proofs) |
| T5 | A bug fix in an existing 2,000-line program in each language (the same bug, ported) | Reading code, diagnostics | Neutral |
| T6 | A ledger with double-entry rules: every transfer conserves the total | Business rules | Fastc with contracts, or Rattle |

T4 and T6 are included because they suit Rattle: a plan that only picks
tasks Fastc is good at proves nothing.

## Protocol

- **Agent:** one model and one harness for every arm, fixed temperature,
  the same system prompt except a per-arm paragraph saying how to
  build, test and find docs. No internet; each toolchain installed in
  advance.
- **Budget:** 90 minutes wall time and a fixed token budget per run.
  The agent stops when it says it is done or the budget runs out.
- **Runs:** 10 per task per arm, from a clean container, with recorded
  seeds. 6 tasks × 5 arms × 10 runs = 300 runs (240 until F+K exists).
- **Machine:** x86-64 Linux with AVX2, 32 GiB of RAM, 12 cores, at
  least 150 GB of disk. Rattle needs this to build: its README gives
  4–6 hours and 32 GiB for the bootstrap, about 10 GB of disk and
  x86-64 only. The current development container (about 16 GB free)
  can't host it, so the benchmark needs its own machine.
- **Toolchains pinned:** the Rattle commit, the Fastc release and the
  Rust version are recorded in the results.
- **Grading:** automatic first (hidden tests, fuzzing, sanitizers, timing).
  Code-quality grading, if any, is done by two reviewers who aren't told
  the arm, on the diff with language-identifying file names removed
  where possible.

## Metrics

| Metric | How it's measured |
|---|---|
| Success | Hidden test suite passes (all, and the fraction passed) |
| Time to first passing build, and to done | From the harness log |
| Edit–check cycles | Compiler or checker invocations until done |
| Tokens | Input and output tokens per run |
| Escaped defects | Hidden tests failed, plus fuzz, property and sanitizer findings on the final program (ASan/UBSan for Fastc and Rust; Rattle's own checks) |
| Memory-safety violations | Any sanitizer report or crash on the fuzz corpus. The aim is 0 for every arm |
| Runtime speed | The reference workload, median of 30 runs, against the reference C or Rust solution |
| Binary size and build time | Stripped size; clean and incremental build times on the same machine |
| Specification held | For T4 and T6: whether the stated rules are proved, checked or merely tested, and whether any run weakened a rule to get a build through |
| Lines of code | Non-blank, non-comment |

**Equal defect detection.** Every arm's final program faces the same
hidden tests, the same fuzz corpus and the same property harness,
driven through a language-neutral interface (its command line or HTTP
API). Sanitizers add to that where a toolchain has them (ASan and UBSan
for Fastc and Rust); Rattle has none, so its sanitizer column is
reported as not applicable rather than as zero findings.

Results are reported per task and arm, with medians and 90% intervals
(bootstrap over runs), never as a single score.

## What would count as Fastc winning

- Higher success and fewer escaped defects than B on T1, T2, T3 and T5,
  at equal or better runtime speed.
- Higher success than R-u and R-p on T1, T2 and T5 within the budget.
- On T4 and T6, fewer escaped defects than B. For F+K, a breakdown of
  how many rules are proved and how many checked. R-p is expected to
  prove more; the question is the cost in time and success rate.

If Fastc loses a task, the result is published with the logs, and the
loss becomes an item in `docs/next-batches.md`.

## Fairness and threats to validity

- **We wrote Fastc's agent docs.** Mitigation: Rattle gets its own
  shipped skills unedited, and Rust gets its standard docs. Any extra
  help is given to every arm or to none.
- **Task selection bias.** Mitigation: T4 and T6 suit Rattle, and the
  task list and grading scripts are fixed before the first run and
  published with the results.
- **Rattle is a research preview.** Its README says it is unmaintained
  and has known holes. Results describe that snapshot, not a product.
  The comparison is not presented as Fastc against Anthropic.
- **One model.** Results may not carry over to other models. If the
  budget allows, a second model is run on T1 and T5.
- **Nondeterminism.** Mitigated by 10 runs per cell and recorded seeds.

## Deliverables

1. `bench/agents/`: task specifications, hidden tests, reference
   solutions, harness and grading scripts (added only after this plan is
   approved).
2. Raw logs, transcripts and machine details, and a results page in
   `docs/performance/` with every number reproducible from the logs.
3. Items for `docs/next-batches.md` from any task Fastc loses.

## Steps

1. Approve this plan, and fix the task list and grading.
2. Write the specifications, hidden tests and reference solutions
   (Fastc, Rust, Rattle), and check each reference passes.
3. Provision the benchmark machine; build Rattle at a pinned commit.
4. Pilot: 2 runs per cell for T1 and T4; adjust the budget, not the
   tasks.
5. Full runs, then grading, then the results page.
6. Repeat with F+K once ADR 0128 K1 and K2 are implemented.
