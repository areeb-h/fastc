# Lessons from Helix

What went wrong in Helix, why, and the fastc rule that answers it. Each rule
names what enforces it: a check that can fail, not a sentence. Paths are in
the Helix repo; `CL` is its `CHANGELOG.md`.

Status: **enforced** (a check runs today), **planned** (the phase that adds
the check), or **open** (no check yet; listed so it isn't forgotten).

## The five root causes

Helix's 35 recorded mistakes come from five causes. Most of them are
structural, so the answers are too.

1. **Three engines, no single source of truth.** A tree walker, a bytecode
   VM and a JIT each decided names, closures and errors in their own way,
   and which code the JIT would take was a hand-kept list of shapes. Every
   new construct opened a silent divergence or a performance cliff.
2. **Tests shaped differently from real use.** Single-file programs, a
   corpus that never read a CSV, lazy benchmarks that skipped the work.
   Gates passed while users found the bugs.
3. **Claims written without measurement, and never rechecked.**
4. **Silent defaults that fail open.** Typos meaning "off", catch-all arms,
   ignored settings.
5. **Semantics chosen per backend, then unified after release.** Division,
   `std`, missing data and name resolution all changed after release.

## 1. One engine

| Helix | fastc rule | Enforced by |
|---|---|---|
| Builtin shadowing gave different answers per engine: mutual recursion printed 4 or 1, exit 0 (ADR 0027:13-40). A walker closure saw a stale variable (`docs/sweep-findings-2026-07.md:40`). | One compiler, one target: every program becomes C. Debug and release differ only in C flags and checks. | **Enforced:** goldens run in debug (ASan, UBSan, leak tracker) and release, with gcc and clang; all four must print the same thing. |
| A function passed as a value made the JIT skip the loop: 72× (ADR 0026). Reduces with a non-literal start (21-53×, CL:4121), float captures (CL:1787) and conditionals in map bodies (CL:1835) silently fell off the JIT. | No eligibility list. Every construct compiles to C the same way; lambdas are specialized (ADR 0007) and stored functions are defunctionalized (ADR 0008). | **Enforced** for lambdas. **Planned** for ADR 0008: a benchmark calling a stored function in an inner loop within 1.2× of a direct call. |
| The JIT called a 4-argument kernel through a 5-argument type, and its ABI matched only on x86-64 by coincidence (CL:65, `docs/audit.md:31`). | The C compiler checks every call: prototypes for all functions, `-Werror` in strict mode. | **Enforced:** `FASTC_STRICT=1` goldens with `-Wall -Wextra -Werror`. |
| `a == b` false while `a <= b && a >= b` true: ints compared as floats (`docs/audit.md:31-40`). | Comparisons are typed in the checker; `int` and `float` never mix implicitly. | **Enforced:** the checker refuses the mix (`err_*` goldens). |

## 2. Tests shaped like real use

| Helix | fastc rule | Enforced by |
|---|---|---|
| Module bugs hid for months because every test was one file (CL:2431). | Every golden also runs split across modules. | **Planned, phase 3.** |
| An O(n²) loop in an imported library survived a release because the linter read only the entry file (CL:3050). | Every check covers every module the program uses. | **Planned, phase 3.** |
| A corpus of 157 files never read a CSV, so the native engine's 3 divergences went unseen (STATE.md:313). | Each phase's goldens include input the way programs get it: files, stdin, sockets. | **Planned, phases 1, 4, 6.** |
| Accumulating in a record field was quadratic: 27.9× per 4× (CL:3073); a map in a record field took 71 s at 128k (STATE.md:404). Found by users. | n vs 4n tests for every way a value can grow: in a local, a record field, an array element, a map. | **Enforced** for strings, arrays and maps in a local, a record field and an array element, and a map of maps (`scripts/growth.sh`, in the gate). |
| Benchmarks timed lazy plans that skipped the work: a 74 ms sort read as 0.11 ms, and one wrong result was published (STATE.md:320). | Every benchmark's output must be byte-identical to C's. | **Enforced:** `bench/run.sh` compares outputs. |
| The test runner ran only the first file, counted a symlinked file 41 times, and skipped uncalled tests (CL:4198, 4058, 208). | `fastc test` is tested by tests of its own, including multiple files and links. | **Enforced** (ADR 0052): `crates/cli/tests/testing.rs` covers several files, a linked file counted once, a link leading outside, hidden folders and nested projects skipped, and no tests found failing. |
| A grouped float sum gave 4-5 different answers in 12 runs (`docs/v0.2.1-fix-plan.md:160`). | Results are identical at any thread count. | **Planned, phase 5:** the determinism test at 1, 2 and N threads. |

## 3. Claims are measured, and remeasured

| Helix | fastc rule | Enforced by |
|---|---|---|
| "Single unsafe block" was 97 blocks in 8 files (`docs/memory-safety.md:17`). | A count quoted in docs is produced by `gate.sh`. | **Enforced** for file sizes and dependencies. **Planned:** `extern` blocks (phase 4). |
| The performance gate printed PASS when all seven workloads failed to run (CL:2323). | A test step that runs nothing fails, and a step that can't run is named. | **Enforced:** fewer than 10 goldens, an expectation file with no program, an empty `.err`, or zero runtime checks each fail; a missing clang or clippy is listed after "GATE PASSED", and fails under `CI`. |
| A stale binary published k7 at 7.0× when it was 3.0× (RESULTS.md:9). | `bench/run.sh` rebuilds the compiler and runtime first. | **Enforced.** |
| "Parity with C" was a huge-page artifact: 1,779 vs 195,388 page faults (RESULTS.md:222). | Benchmarks state allocator and huge-page settings for every language. | **Enforced in prose** (README notes C with the glibc tunable). **Open:** report page faults. |
| "Permanent exclusion" of transcendentals from the JIT was false (CL:1820), and so was a stack-headroom claim (memory-safety.md:130). | A limit is stated with the test that shows it. | **Open:** a deep-recursion golden stating the frame limit. |
| Fixes worth 43×, 10× and 36× moved no benchmark (RESULTS.md:82). | Every performance change names the benchmark that shows it. | **Enforced by review**; README speed numbers are still copied by hand (**open:** generate them from `bench/run.sh`). |

## 4. Fail closed

| Helix | fastc rule | Enforced by |
|---|---|---|
| `HELIX_CAP=enfroce` failed open to full authority (CL:3431). `HELIX_DF_ENGINE=native` was ignored by a release (CL:3628). | A setting with an unknown value is an error, never "off". | **Enforced:** `FASTC_STRICT=yes` is an error since this change (it used to mean off). The gate checks every setting is documented. |
| Memo keys covered only Int and Float, so other arguments went exponential (CL:2293). Catch-all arms meant a new `Value` variant raised no errors (STATE.md:530). | Matches over the compiler's own types list every case where a new case changes meaning. | **Enforced by Rust's exhaustiveness** for HIR and types; catch-alls only in walkers that ignore what they don't look at. |
| Values over 1 GB aborted the process with SIGABRT (CL:47, 4276). | Every size is computed first and checked; past the cap is a clean panic with exit 101. | **Enforced** for arrays (`fc_mul_size`) and strings: every string method sizes its result first (`runtime/src/str.c`); `panic_too_large` pins the message. |
| Sockets leaked into child processes (CL:61). A database URL error printed the password (STATE.md:180). | Every descriptor is close-on-exec. Errors never print a connection string. | **Planned, phases 4 and 6:** a golden spawning a child, and one with a bad URL. |

## 5. Semantics settled once, before release

| Helix | fastc rule | Enforced by |
|---|---|---|
| Float division by zero was made an error, then IEEE `inf` weeks later (ADR 0036 vs 0048). `std` and name resolution changed after release. | Each semantic decision is an ADR, accepted before code (ADR 0001). Division is settled in ADR 0009, before phase 1. | **Enforced by process**; ADRs 0001-0009. Each of ADR 0009's rules has a golden (`division`, `panic_div_min`, `err_division`). |
| A written policy was "true of the ADR and false of the binary"; 12 divergences, 5 in no ADR (ADR 0036:280). | Each ADR's decisions have goldens; a decision without one isn't accepted. | **Open:** a list in each ADR of the goldens that test it. |
| Native namespaces were rewritten into flat string keys, then reversed; nine benchmarks rotted and broke v0.1.0 (ADR 0017, CL:4392). | Names resolve to definitions, never by rewriting text. Benchmarks build in the gate. | **Planned, phase 3** (names). **Enforced:** `gate.sh` builds every `bench/*.fc` in strict mode and checks its formatting. |
| Normal-equations regression scored 0 correct digits on NIST's Filip set (CL:608). | Numeric library code is tested against reference datasets, not only against itself. | **Planned** with any numeric `std` module. |

## Release and distribution

| Helix | fastc rule | Enforced by |
|---|---|---|
| Release binaries needed glibc 2.39 and wouldn't run on Ubuntu 22.04, Debian 12 or RHEL (CL:3894). | Release builds can be fully static with musl: hello world is 59 KB, needing no libc on the target. | **Planned, phase 6:** `fastc build --static`, tested in a `FROM scratch` image. |
| v0.1.0 couldn't be installed: 404 downloads, six jobs racing to create one release (CL:4385). | The install path is tested before a release: download, verify the hash, run. | **Planned** with the first release. |
