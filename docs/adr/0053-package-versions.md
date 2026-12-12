# ADR 0053 — Package names and versions

- **Status:** Proposed 2026-12-12.
- **Date:** 2026-12-12
- **Builds on:** ADR 0051 (packages), ADR 0052 (`fastc test`),
  `docs/research/dependency-contract.md`.

## Context

ADR 0051 made a dependency a repository URL and a commit. It's exact and
safe, but nobody wants to type either, there are no versions to upgrade
between, and one name can have only one source in the whole tree, which
the dependency contract says is wrong.

The incumbents each solve part of this and break something else:

| | npm | Cargo | Go |
|---|---|---|---|
| Finding a package | central server | central server | the URL is the name |
| Picking a version | newest matching, on the day | newest matching, on the day | minimal version selection |
| Two majors in one program | duplicated freely | allowed, confusing errors | major in the import path |
| Semver kept honest | no | no (lints only) | no |
| Code runs on install | `postinstall` | `build.rs` | no |
| Deleted versions | left-pad | yank only | proxy keeps them |

## Decision

### 1. Writing it

```sh
fastc add json                 # the newest version
fastc add json@1.4             # at least 1.4.0, below 2.0.0
fastc add yaml --git https://github.com/someone/fastc-yaml   # no index entry needed
fastc update                   # move every dependency to its newest compatible version
fastc update json              # just one
```

```toml
[dependencies]
json = "1.4"
yaml = { git = "https://github.com/someone/fastc-yaml", version = "0.3" }
draft = { git = "https://github.com/me/draft", rev = "3f2a9c1" }
shared = { path = "../shared" }
json2 = { package = "json", version = "2.0" }
```

- `"1.4"` means at least 1.4.0 and below 2.0.0; `"0.3"` means at least
  0.3.0 and below 0.4.0, since below 1.0 the minor is the breaking
  number; `"=1.4.2"` means exactly that.
- A git dependency with `version` takes its versions from the
  repository's tags (`v0.3.1`), as Go does: no index needed. `rev` pins a
  commit, as ADR 0051, for unreleased code.
- `package = "json"` imports a package under another name.

### 2. The index is a git repository

- `fastc add json` looks the name up in the index: a git repository with
  one file per package, `packages/json.toml`, listing its repository and
  every published version with its commit, sha256, exported-API hash and
  capabilities (section 5).
- **Records are append-only.** A version, once published, never changes:
  its sha256 is in the index and in every lock that used it. A version
  can be yanked, which stops new resolutions picking it; it is never
  deleted, so no build that locked it breaks.
- The index's git history is the transparency log: a record changed after
  the fact shows up as a commit, and `fastc index check` (run by the
  index's CI) refuses any commit that alters an existing version.
- No server: the index is cloned into the cache and pulled when `add`,
  `update` or `sync` needs a version it doesn't have. Builds stay offline.
- Its home is chosen before the first public release. Until then
  `FASTC_INDEX` names it, and the tests use a local one.

### 3. Picking versions: minimal version selection

- Each dependency asks for a minimum within one major. The version used
  is **the highest of those minimums**, never newer, as in Go. The result
  depends only on the manifests, not on the day you resolve, so the lock
  records it rather than deciding it.
- Upgrading is explicit: `fastc update` raises the minimums in
  `fastc.toml` to the newest compatible versions and re-locks.
- No solver: each major is resolved on its own, in one pass.

### 4. Majors are separate packages

- `json` 1.x and `json` 2.x are different packages that can both be in a
  program. A package imports only its own dependencies (ADR 0051), so
  each sees the major it asked for, with its own types: a `json@1.Value`
  is not a `json@2.Value`, and mixing them is a type error naming both.
- This replaces ADR 0051's one-source-per-name rule: within a major there
  is one version, chosen by section 3; across majors, both coexist.
- Graph paths become `<pkg>/json@1/…`, so C names and caches tell them
  apart.

### 5. The compiler keeps semver honest

```sh
fastc publish          # in the package's repository, at tag v1.5.0
```

- `fastc publish` refuses to publish unless:
  - the working tree is clean and `HEAD` is tagged with the version;
  - `fastc test` passes;
  - **the exported API allows the version number.** The checker computes
    the package's exported API (every exported function's signature,
    every exported type's fields and variants). Compared with the last
    published version, removing or changing anything needs a new major;
    adding needs a new minor; neither, a patch. This is checked, not
    advised, as Elm does.
- It then writes the version's record and pushes it as a branch for the
  index's maintainers to merge.

### 6. The lock records what each package can do

- Each version's record lists its **capabilities**, computed from its
  source: `c` with the libraries its `extern` blocks link, and the `std`
  modules it imports (`std.net`, `std.http`, `std.sqlite`).
- `fastc add` prints them. **An update that gives a package a capability
  it didn't have stops** and names it, until run again with
  `--allow json`: a parsing library that starts opening sockets is the
  shape of a supply-chain attack.
- `fastc.lock` lists each package's capabilities, so a review of the
  lock's diff shows them.
- **Capabilities are a review signal, not a sandbox.** Nothing stops
  code at run time. `c` in particular means anything: C called through
  an `extern` block can open sockets or files without importing a `std`
  module, so a package that gains `c` is the change to read most
  carefully. Isolating packages at run time is a separate problem, not
  decided here.

### 7. Unchanged from ADR 0051

Source-only packages, nothing run on `add`, `sync` or `update`, the hash
as the trust boundary, the cache keyed by hash, and offline builds.

## Consequences

- Short names and versions, with resolution that never depends on the
  day, majors that coexist, semver the compiler enforces and capability
  changes that need consent.
- Publishing needs the index's maintainers to merge a record: a review
  step, and a cost while the ecosystem is small.
- `fastc publish` depends on `fastc test` (ADR 0052) and on the checker
  exporting a package's API in a stable form.

Exit checks:

- a local index and local repositories: `add` by name and by
  `name@version`, a git dependency resolved from tags, `update`, a yanked
  version skipped by new resolutions but kept by an existing lock;
- minimal version selection across a diamond (two packages asking for
  `text` 1.2 and 1.4 get 1.4, never 1.5 when it exists);
- two majors in one program, and the type error when they mix;
- `fastc publish` refusing a removed export in a minor, a changed
  signature in a patch, an untagged or dirty tree, and failing tests;
- an update that adds `std.net` stopping until `--allow`;
- `fastc index check` refusing a commit that changes a published record.

## Not decided here

- **Who may publish a name**, and how the index proves it. A first
  version can rely on the maintainers' review; signatures come later.
- **Where the index lives** (section 2).
- **A capability for files and processes,** once std has modules for
  them.

## Rejected alternatives

- **A package server, as npm and Cargo.** It must be run, paid for and
  trusted, and the hash already gives the trust; a git repository gives
  storage, history and review for free.
- **URLs as names everywhere, as Go.** Precise, but long to type and tied
  to a host. Git URLs stay available for packages outside the index.
- **Newest-matching resolution with a solver.** Results change with the
  day, and the solver is the hardest part of every package manager.
- **Majors in the import path** (`import json.v2`). Every import changes
  on an upgrade; with each package seeing only its own dependencies, the
  manifest says it once.
