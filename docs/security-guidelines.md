# Security guidelines

These rules apply to every change to the compiler, the runtime, the standard
library, the scripts, the workflows and the website, by people and by agents.
They extend [principles.md](principles.md) (14, security by construction) and
[engineering-assurance.md](engineering-assurance.md); reporting is in
[SECURITY.md](../SECURITY.md), planned work in
[security-roadmap.md](security-roadmap.md), and what a build promises and trusts
in [threat-model.md](threat-model.md).

## 1. Disclosure: the repository is public

- Never commit, push, or put in an issue, pull request, commit message,
  ADR, benchmark or changelog the details of an unfixed vulnerability: the
  faulty code path, a proof of concept, an exploit input or a crashing test
  case. Report it privately (SECURITY.md) and keep the details out of git
  until the fix is released.
- A fix commit says what it changes in neutral terms ("bound the header
  count", "check the length before the copy"). Its regression test may
  land with it, as long as the test does not explain how to attack an
  unpatched release.
- Changelog entries for security fixes are written at release time.

## 2. Untrusted input

Treat as hostile, and bound in size, depth and count:

- HTTP requests: request line, headers, bodies, cookies, query strings,
  paths, and the timing of all of them;
- JSON and every other decoded format;
- files and directories a program reads, including SQLite database files;
- environment variables and command-line arguments of a served program;
- package sources, lockfiles and git metadata fetched by `fastc add`,
  `fastc sync` and the module loader;
- source text given to the compiler, `fastc lsp` and `check-buffer`: a
  crash there is a bug, a hang or exponential time is a denial of service
  for editors and agents.

## 3. C code: `runtime/` and `std/*.c`

- Every size computation that can overflow uses `fc_mul_size` (or an
  equally checked helper); no `int` lengths, no unchecked `int64_t` to
  `size_t` casts, no signed/unsigned comparisons on lengths.
- Every read and write is bounded by a length known at that point. No
  `strcpy`, `strcat`, `sprintf` or `gets`; never pass program data as a
  format string.
- No allocation sized by an attacker-controlled number without a limit.
  Limits are named constants or configuration, documented where the API is.
- Check every allocation and system call result; a failure panics or
  returns an error, it never continues with a null or partial value.
- Wipe secret material when it is freed (passwords, keys, tokens).
- Panic and error messages must not print request data, secrets or
  connection strings with passwords.
- Global mutable state is a future data race (ADR 0107): say in a comment
  how it is initialized and which thread may touch it.

## 4. The compiler

- A check the language promises (bounds, overflow, division by zero,
  ownership, region escape, linear blocks) may be removed only on a fact
  the checker proves, with a negative test showing the check firing where
  the fact does not hold, and verification in `--debug` builds.
- Generated C must not perform undefined behavior before a check runs
  (signed overflow, out-of-range shifts, misaligned or aliasing access
  through `layout(packed)`): the C compiler may delete the check.
- Each optimization keeps its off switch and its differential test against
  the canonical profile, as O2–O4 and RI1 do.
- `extern` declarations and link options must not let source text inject
  arbitrary flags into the C compiler or linker command line. The compiler
  never runs a shell.
- A program the checker accepts that breaks memory safety is a security
  bug, not only a correctness bug: report it privately (section 1).

## 5. Secrets, logs and SQL

- `Secret[T]` values never reach formatting, interpolation, logs, panics,
  JSON or HTTP responses unless the program unwraps them explicitly.
- Logged values have newlines and control characters escaped, C1
  controls, U+2028, U+2029 and bidirectional controls included.
- SQL text is built only from literals and checked identifiers; runtime
  values are always bound parameters. A new SQL API keeps that rule in its
  types, not in documentation.
- PostgreSQL connections to non-local hosts use `sslmode=verify-full`.

## 6. Supply chain

- Dependencies follow ADR 0131: minimal, not zero; audited libraries for
  security-critical code; a Fastc replacement only once it matches the
  original on correctness, security and performance.
- No new Rust crate dependency without an ADR. New system libraries are
  listed in SECURITY.md's table.
- Bundled code (SQLite in the compiler) is updated when upstream publishes a
  security fix; record the version in the commit. Programs use the system's
  libsqlite3 and libpq, so std code must not rely on how they were built.
- GitHub Actions are pinned by commit SHA, workflows declare the smallest
  `permissions:`, and `${{ github.event.* }}` values never appear inside
  `run:` scripts. No `pull_request_target` that checks out pull request
  code.
- Build tools fetched by a workflow come from a lockfile with integrity
  hashes, installed without their install scripts (the VS Code extension's
  `npm ci --ignore-scripts` from `editors/vscode/packaging/`), with a fixed
  toolchain version.
- A release is published only from a commit of `main` on which every check
  a pull request must pass has passed, the full gate among them
  (`scripts/release-qualify.sh`). Only a repository
  administrator may create a `v*` tag, and none may be moved or deleted: the
  workflows of older tags have no such checks.
- Changes to `scripts/install.sh` and the release workflow get a security
  review. The installer must not run binaries it did not verify, and
  installs nothing but the compiler: for the VS Code extension it only
  prints the commands for the user to run.
- Never commit credentials, tokens or private keys; local configuration
  with secrets stays untracked.

## 7. Tests and evidence

- Every security fix lands with a regression test that fails without it.
- Run the affected tests under `--debug` (AddressSanitizer, UBSan, leak
  tracking) as well as in release builds; `scripts/gate.sh` per
  engineering-assurance.md. Never report a skipped check as passed.
- Parsers of untrusted input (HTTP, JSON, SQL results, PostgreSQL messages,
  the lexer and parser) keep or gain a fuzz or property test.
- `.github/workflows/security.yml` runs on every pull request and on
  `main`: `scripts/security-lint.py` (actions pinned by SHA, scoped
  permissions, no untrusted `${{ }}` in scripts, no outside crates,
  installer checks), Clippy, the runtime under ASan and UBSan, every
  golden program as a release build compiled by GCC with ASan, the
  ownership, block, region and fusion suites in a debug compiler,
  generated ownership comparisons and rejection diagnostics, the std
  boundary suites, HTTP parser fuzz, JSON mutations, cryptographic
  buffer cleanup, digest comparisons and authentication goldens. It also
  checks the Fastc sources' formatting and the compiler's Fastc ports
  against the Rust ones. A new security test joins one of its jobs once
  it can be public.
- `.github/workflows/gate.yml` runs the full gate on every pull request and
  on `main`, its stages split into jobs that run at the same time
  (`scripts/gate-jobs.sh` fails if a stage is in none). Its last job,
  `gate`, passes only when all of them have.
- `crates/cli/tests/force_secret.rs`, part of the gate, runs every golden
  program with every record, sum, tuple, optional and error set wiped as a
  `Secret` is (`FASTC_FORCE_SECRET`), so a feature is tested with secrets
  before anyone combines them. It finds a value wiped too early, not one
  never wiped. `crates/cli/tests/secret_zeroization.rs` checks that some
  wipes are in the generated C; no test yet checks that every value is
  wiped, so a change to that code needs a review that does.
- `.github/workflows/nightly.yml` runs on `main` every night: `std.par`
  under ThreadSanitizer, random programs compared between GCC, Clang,
  sanitizers, the research lowerings and WebAssembly
  (`scripts/fuzz-programs.py`), and long HTTP and JSON fuzzing. A failure is
  a bug to fix before the next release. Its log is public, so it gives the
  seed to run again, not the crash or the input.

## 8. Changes that need a security review before merging to `main`

- `runtime/`, `std/*.c`, `crates/data/`;
- the checker's ownership, region, borrow, block and range/bounds facts, and
  any code in `crates/emit_c` that omits or weakens a runtime check;
- `std.http`, `std.net`, `std.json`, `std.auth`, `std.crypto`,
  `std.secret`, `std.log`, `std.sql`, `std.sqlite`, `std.postgres`,
  `std.fs`, `std.process`;
- the compiler driver's C compiler invocation, cache and module/package
  loading;
- `scripts/install.sh`, `.github/workflows/`, release packaging;
- new concurrency (ADR 0107): shared state, reference counts, thread
  start-up.

The review is done by an AI agent, since the project has one maintainer
(2026-12-26). It counts only when:

- the reviewer starts fresh: it did not write the change, and is given the
  change and these guidelines, not the author's conclusion that it is safe;
- it tries to break the change by building and running programs, and says
  what it ran and what it did not check;
- it reviews the commit that merges. A fix made after it is reviewed too,
  at least as its own diff;
- its verdict and the reviewed commit are written in the pull request. The
  details of an unfixed vulnerability are not (section 1).

A review adds to the required checks and never replaces one. It is not an
independent audit, and no document calls it one.
