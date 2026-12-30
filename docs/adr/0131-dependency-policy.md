# ADR 0131: Dependencies: minimal, not zero

- **Status:** Accepted 2026-12-22 (owner decision). The policy below is
  decided; the work it asks for (an SBOM, vulnerability monitoring,
  `fastc build --static`, the review of `std.crypto`) is planned, not
  done, and section 6 lists what exists today.
- **Date:** 2026-12-22
- **Builds on:**
  - `docs/security-guidelines.md` section 6 (supply chain) and
    `SECURITY.md`'s table of what Fastc ships and what it takes from the
    system;
  - ADR 0071, ADR 0097 and ADR 0112 (self-hosting: the front end ported
    to Fastc, step by step, at parity with the Rust one);
  - ADR 0096 (native-backend research);
  - ADR 0056 (JSON), ADR 0125 (std.xml, proposed) and ADR 0086 (exact
    decimals, proposed);
  - ADR 0061 (std.crypto and std.auth);
  - ADR 0084 (PostgreSQL).

## Context

Fastc is meant for services that handle money: banking back ends, ledgers,
payment integrations. For them, every line of code in a program's binary
is code someone may have to audit, patch and answer for. There are two
ways to get that wrong:

- **Too many dependencies.** Each library brings its own vulnerabilities,
  its own update cadence and its own build. A wide dependency tree is the
  usual route for supply-chain attacks.
- **Too few.** Rewriting a mature, audited library (a TLS stack, a SQL
  engine, a C library) costs years. The rewrite starts with none of the
  original's audits, fuzzing history or fixed bugs, so it is less safe.

The project owner decided between them: keep a small set of established
C dependencies and write in Fastc only what gains something measurable
from being written in Fastc.

## Decision

### 1. Principles

1. **Minimal dependencies, not zero.** A dependency is added only when
   writing the code ourselves would be less correct, less secure or much
   slower to reach the same quality.
2. **Audited libraries for security-critical code.** Cryptography,
   TLS, database wire protocols and the C library come from established,
   reviewed projects unless section 4 says otherwise.
3. **Fastc implementations where Fastc measurably wins.** "Measurably"
   means a stated benchmark, a correctness property the checker proves,
   or an attack surface removed. It does not mean preference.
4. **Replacement needs equivalence.** A Fastc component replaces a
   dependency only when it matches it on correctness (the same test
   corpus, differential tests against the original), security (fuzzing,
   sanitizers, the review the guidelines' section 8 asks for) and
   performance (the benchmark the replacement claims). The self-hosting
   scripts, which compare every Fastc port with its Rust original over
   the whole corpus, are the model.
5. **Pinned and recorded.** Every dependency has an exact version or
   commit. A build can say what went into it (section 5).
6. **Watched.** Each dependency's security advisories are followed. A fix
   is taken when it is published, and the commit records the version
   (as the guidelines already require for the bundled SQLite).
7. **Static and dynamic linking both supported.** Static linking is the
   default to aim for in deployed services. The binary then carries
   exactly the versions that were tested. Dynamic linking stays
   available, for systems where the distribution's security updates
   must apply without a rebuild.

### 2. What stays a dependency

| Component | Why it stays | How Fastc takes it today |
|---|---|---|
| SQLite | The most tested SQL engine there is; a rewrite would be less safe | Bundled in the compiler for schema checks (`crates/data/sqlite/`, 3.55.0); the system's libsqlite3 for `std.sqlite` |
| libpq | PostgreSQL's own client and wire protocol | The system's |
| OpenSSL (or the TLS library libpq uses) | TLS is security-critical and heavily audited | Through libpq only; `std.http` has no TLS and is served behind a terminating proxy |
| musl or glibc | The C library | The system's; `musl-gcc -static` builds of std.net programs are tested |
| GCC or Clang | The C compiler the C backend targets | The system's, chosen by `CC` |
| pthreads | Threads for std.par and server workers | The system's, through `-pthread` |

There are no Rust crates outside this repository (`Cargo.lock` lists
only Fastc's own). That stays the rule: a new crate needs an ADR, as the
guidelines already say.

### 3. What Fastc writes itself

These are written in Fastc, or in Fastc's runtime and std C shims,
because Fastc gains something from them:

- **The compiler front end.** It is being moved from Rust to Fastc step
  by step (ADR 0071, ADR 0097, ADR 0112). The Rust compiler stays
  authoritative until each port is at parity on the whole corpus.
- **JSON** (std.json, ADR 0056). Typed decoding checked against declared
  types, without a reflection layer or a separate schema library.
- **XML** (std.xml, ADR 0125, proposed). Banking formats such as
  ISO 20022 need typed decoding with paths that are checked at compile
  time.
- **Exact decimal arithmetic** (std.decimal, ADR 0086, proposed). Its
  rounding, widths and overflow rules are facts the checker can use and
  prove. A C decimal library could not tell the checker those things.
- **Native code generation** (ADR 0096, research). Today the C compiler
  is the backend; native generation is research and replaces nothing
  until principle 4 is met.

### 4. An open decision: std.crypto

`std.crypto` implements SHA-256, HMAC-SHA256, BLAKE2b and Argon2id
itself (`std/crypto.c`). They are written from their specifications and
tested against the published vectors (ADR 0061). That is the kind of
security-critical code principle 2 would take from an audited library.
Two ways to settle it:

- **Keep them, and treat them as section 3 code.** They then need what
  principle 4 asks of a replacement: differential tests against a
  reference implementation (libsodium or OpenSSL's libcrypto), fuzzing,
  constant-time checks for the comparisons and the MAC, and a security
  review.
- **Take them from an audited library.** libsodium covers BLAKE2b,
  Argon2id and the random source; OpenSSL's libcrypto covers SHA-256
  and HMAC. The cost is one more system library in `SECURITY.md`'s
  table, or a bundled one.

Until the owner decides, `std.crypto` stays as it is at its
Experimental level (`docs/stability.md`). Its Preview checklist
already asks for an independent review (ADR 0070 section 5), and the
first option adds the differential tests and fuzzing to that review.
Nothing else is built on these primitives beyond std.auth.

### 5. Recording what went into a build

Planned, not implemented:

- **SBOM.** `fastc build` will be able to write a software bill of
  materials for a program in a standard format (SPDX or CycloneDX). It
  will list the compiler version, the runtime and std sources by digest,
  each package from `fastc.lock`, each C library linked and how (static
  or dynamic, with its version where the system reports one), and the C
  compiler. The release workflow will publish one for the compiler
  itself.
- **Static builds.** `fastc build --static` will link against musl and
  be tested in an image with no libc. This is already planned as phase 6
  in `docs/helix-lessons.md`.
- **Monitoring.** A scheduled check will compare each pinned version with
  its project's published advisories: the bundled SQLite, and the
  versions recorded in release SBOMs.

### 6. Where things stand

| Item | State |
|---|---|
| No outside Rust crates | Enforced by `scripts/security-lint.py` in the security workflow |
| Bundled SQLite updated on upstream security fixes | Required by the security guidelines; done by hand |
| GitHub Actions pinned by commit, build tools from lockfiles with hashes | Enforced |
| Package dependencies pinned (`fastc.lock`, content digests) | Experimental (`fastc add`, `fastc sync`, `fastc verify`) |
| Static linking with musl | Works by hand (`musl-gcc -static`, nightly workflow); no `--static` flag |
| SBOM | Not implemented |
| Advisory monitoring | Not implemented |
| std.crypto decision | Open (section 4) |

## Consequences

- A proposal to add a library has to show that writing the code would be
  worse. A proposal to replace one has to show equivalence, with the
  tests to prove it.
- The ADRs for std.json, std.xml and std.decimal have their reason
  written down: the checker can use what those modules know.
- The self-hosting work keeps its rule: the Rust compiler stays
  authoritative until each port is at parity.
- Static linking makes a deployed binary reproducible and auditable. The
  cost is that a libc or SQLite fix needs a rebuild. Section 5's
  monitoring is what tells an operator when a rebuild is due.
- `SECURITY.md`'s table remains the list of what Fastc takes from the
  system. This ADR says when that list may grow.
