# Threat model and trust base

Status: the promises are current for v0.3.4 (2027-01-01); numbers that name a
version are from that version. This page says what a Fastc
build promises, what it relies on to keep that promise, what it doesn't
promise, and how the promise is tested. Report a break of it privately, as
[SECURITY.md](../SECURITY.md) says.

Fastc's guarantees are **checked and tested, not proved.** The checker
reasons about each program and the compiler adds run-time checks where
it can't show that one is unnecessary. No part of that reasoning is
machine-checked, and the C compiler that builds the result is trusted.
Where this documentation says a check is "proven" unnecessary, it means
the checker's own reasoning ([ADR 0012](adr/0012-proven-checks.md),
[ADR 0118](adr/0118-loop-bounds-and-overflow-blocks.md)), not a machine-checked proof.

## 1. What a program the checker accepts is promised

For code written in Fastc, built by a release compiler:

- **Memory safety.** No read or write outside a value, no use of freed
  memory and no double free. Values are released automatically
  (ADR 0067); a `region` frees what it made when it ends, and the checker
  refuses values that would escape it; std.memory blocks are freed by the
  program, and the checker refuses any path that leaks one, uses it after
  it is freed or frees it twice.
- **Checked operations.** Integer overflow, an index out of bounds,
  division by zero and an invalid size stop the program with a panic: a
  message with the file and line on stderr and exit status 101. A stack
  overflow in a release or `--fast` build prints `panic: stack overflow`
  and exits 101.
- **No undefined behavior in the generated C.** The emitted C performs
  no operation the C standard leaves undefined, so the C compiler can't
  delete a check ([security guidelines](security-guidelines.md) section 4).
- **Typed failures.** An error a function can fail with is in its type,
  and one that reaches the end of `main` ends the process with status 1
  and a report.
- **Std library guarantees.** `Secret` values aren't printed or logged
  without `.reveal()`; SQL in `sql { }` blocks is checked against the
  schema and its values are bound, never spliced into the text; std.http
  bounds what it reads and holds (request head and body sizes, a buffer
  budget per worker, connection limits; a file answer is sent from the
  file in pieces, never held), refuses response headers and
  cookies that could add lines or attributes or contradict its own
  framing, redirects off the site unless asked (`external: true`), and
  serves `files` only from regular files under the folder, links not
  followed. Query parameters are the client's text, not confined paths.
  std.postgres logs in only over TLS that verifies the server, or, with
  `insecure_local`, only to a Unix socket or a loopback address; where
  it connects is settled before anything is sent and given to libpq
  explicitly, so the environment and name lookups can't redirect it
  (ADR 0084).
- **The compiler's inputs.** A `fastc.toml` found above a file is used
  only if it, its lock and their folder belong to the user running
  fastc or to root and others can't change them (ADR 0113), so a
  manifest another user leaves in a shared folder can't choose what a
  build reads.
- **Deterministic parallelism.** std.par runs functions the checker
  accepts as pure and gives the sequential result at every thread count.
  Programs have no other shared-memory threads.

A program the checker accepts that breaks one of these is a
vulnerability, even when the feature is experimental.

## 2. What is not promised

- **Resource exhaustion.** Running out of memory ends the program
  through the panic path; the operating system may kill it first under
  overcommit. Time, memory use and stack depth aren't bounded by the
  language ([resource exhaustion contract](resource-exhaustion-contract.md)).
  The compiler bounds the size of types and values it accepts (0.2.13),
  so a short source file can't make it use gigabytes.
- **Side channels.** Timing, cache and power behavior. std.crypto
  compares bytes in constant time (ADR 0061); nothing else promises to.
- **`extern` code.** A C function named by `extern` runs with no checks.
  Its declaration is trusted: a wrong signature or a C bug voids the
  guarantees above for the whole program.
- **Program logic.** A program that passes the checker can still compute
  the wrong answer, loop forever or panic. Tests, `assert` and case
  tables are how to catch that; contracts (`requires`/`ensures`,
  [ADR 0128](adr/0128-contracts.md)) are proposed, not implemented.
- **Debug and release builds being identical.** `--debug` adds
  AddressSanitizer, UndefinedBehaviorSanitizer and leak tracking; a
  program behaves the same in every build only when it doesn't panic.

## 3. The trust base

Everything below is trusted: a bug in any of it can break the promise.

| Component | Role | How it is checked |
|---|---|---|
| rustc and Cargo | Build the compiler | The compiler has no dependencies outside this repository (`Cargo.lock`) |
| The parser and checker (`crates/syntax`, `crates/check`) | Accept or refuse a program; produce every fact that removes a check: ownership moves, regions, `borrow` and `mut` parameters, linear blocks, bounds and overflow facts, size limits | Golden tests, negative tests for each removed check, verification in `--debug` builds; **not re-checked independently** (proposed in [ADR 0129](adr/0129-check-report-and-certificates.md)) |
| The C emitter (`crates/emit_c`) | Lowers checked programs to C, including resumable frames | Golden tests in debug and release builds, differential tests of each optimization against the canonical lowering, cancellation at every resume point |
| The C runtime (`runtime/`) and std's C (`std/*.c`) | Memory, strings, arrays, maps, output, HTTP, crypto, scheduling | About 1,600 runtime checks, native and under ASan and UBSan; the rules in [security guidelines](security-guidelines.md) section 3 |
| GCC or Clang | Compile and optimize the C | Trusted; Fastc emits only defined C so the optimizer can't remove a check |
| libc, libsqlite3, libpq and its TLS library | System libraries programs link | Trusted; their vulnerabilities belong to those projects |
| GCC, musl and SQLite in the build image (`docker/`) | Build programs and become part of them | Trusted; the base image is pinned by digest, and a cure needs a new image and a new build |
| The bundled SQLite (`crates/data/sqlite/`) | Schema checks in the compiler | Pinned source in the repository |
| Linux | Processes, memory, sockets, timers | Trusted |
| The release workflow and installer | Build and deliver the compiler | Checksums and GitHub build attestations ([SECURITY.md](../SECURITY.md)) |

Experimental research code (`compiler/`, `crates/nir`) isn't part of the
shipped compiler and isn't in the trust base.

## 4. Kinds of failure that remain possible

Listed as kinds, never as specific unfixed bugs (security guidelines
section 1):

- the checker accepting a program it should refuse, through a gap in one
  of its analyses (ownership, regions, linear blocks, check removal);
- the emitter generating C that is wrong, or undefined before a check;
- the C compiler or a system library miscompiling or misbehaving;
- the compiler, `fastc lsp` or `check-buffer` crashing, hanging or using
  excessive time or memory on hostile source text;
- a std module mishandling hostile input (HTTP, JSON, files, databases).

## 5. How the promise is tested

- **Golden programs** (457 at v0.2.13): each is compiled and its output
  compared on every change, in debug builds under AddressSanitizer and
  UndefinedBehaviorSanitizer, and built in release mode under
  AddressSanitizer.
- **Negative tests** for every removed check, showing the check firing
  where the fact doesn't hold, and verification of the fact in `--debug`
  builds.
- **Differential tests**: each optimization keeps an off switch and is
  compared with the canonical lowering.
- **Cancellation**: every resumable program is cancelled at every resume
  point, with every function made resumable, and checked for leaks.
- **Threads**: std.par under ThreadSanitizer.
- **Self-hosted ports**: the Fastc ports of the lexer, parser, formatter
  and parts of the checker are compared with the Rust components.
- **The full gate** (`scripts/gate.sh --full`, 25 stages) runs all of the
  above before a change reaches `main`.
- **Red-team audits by AI agents.** The December 2026 audit of the
  checker, the emitter, the runtime and std.http found 12 problems, all
  fixed in 0.2.13 before their details were published: gaps in the linear
  check for std.memory blocks, a slice loop sharing storage, a std.par
  arity check, std.http buffering and response header checks, misaligned
  packed reads, unbounded type sizes, `print` arguments evaluated twice, a
  formatted float cut short, and two panics on malformed input (the parser
  and `uuid.parse_urn`). Each fix had its own review and full gate. Later reviews led to the
  security fixes in 0.3.2, 0.3.3 and 0.3.4 ([changelog](../CHANGELOG.md)). No outside
  firm has audited Fastc.

## 6. Compared with a proved toolchain

A verified toolchain such as Anthropic's Rattle proves a theorem about the
executable and doesn't trust its own analyses, because an independent
kernel re-checks them. Fastc doesn't: its checker is trusted, and its
evidence is testing. The planned step toward independent checking is
[ADR 0129](adr/0129-check-report-and-certificates.md): a report of every
check a program keeps, and a small separately written checker that
re-checks the facts behind every check removed. See the
[Rattle study](research/rattle-study.md) for the comparison.
