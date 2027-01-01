# Security

Z27 is the new name of Fastc; until 0.4.0 the command and this repository keep
the old one.

> [!WARNING]
> **Don't use Z27 in production yet.** It is experimental and no independent
> firm has audited it. Don't trust it with people's data, money or a public
> service.

**Found a fault?** [Report it privately](https://github.com/areeb-h/fastc/security/advisories/new).
Please don't open a public issue.

## How secure is it, honestly?

**What it's good at.** The compiler refuses, or the program stops at, reads and
writes outside a value, use of freed memory, silent overflow, forgotten errors
and data races. Values in `sql { }` never become part of the SQL text, and a
`Secret` isn't printed unless you ask.

**What stands against that.** The compiler is young. Its reasoning is tested,
not proved, and it trusts GCC or Clang, the C library and Linux. The security
reviews so far were done by AI agents that hadn't written the code. One audit
in December 2026 found 12 problems, fixed in 0.2.13, and 0.3.2, 0.3.3 and
0.3.4 fixed security faults too. Expect more to be found.

The [threat model](docs/threat-model.md) lists every promise, what it rests on
and how it's tested.

## Reporting a vulnerability

Use [GitHub's private form](https://github.com/areeb-h/fastc/security/advisories/new)
(the **Security** tab, then **Report a vulnerability**), not a public issue,
pull request or discussion.

Include what you can of: the Fastc version (`fastc version`), the platform
and C compiler, a minimal program or input that shows the problem, what you
expected and what happened. You will get an acknowledgement, and a fix or an
explanation, through the same private report. Once a fix is released the
advisory is published, crediting you unless you ask otherwise.

## Supported versions

| Version | Security fixes |
|---|---|
| The latest release (0.3.4) | Yes, in the next release |
| Anything older | No: update |

## Scope

In scope: the compiler (`crates/`), the C runtime (`runtime/`), the standard
library and its C shims (`std/`), the installer (`scripts/install.sh`), the
release workflow and its artifacts, and the guarantees the language states:
memory safety, checked arithmetic and bounds, ownership, `Secret` handling,
typed SQL and the HTTP server's parsing and limits. A program the checker
accepts that breaks one of those guarantees is a vulnerability. The
[threat model](docs/threat-model.md) states the guarantees, what they rely
on and how they are tested.

What Fastc ships and what it takes from the system:

| Component | Source |
|---|---|
| Rust crates | None outside this repository (`Cargo.lock` lists only Fastc's own) |
| SQLite in the compiler (schema checks) | Bundled in `crates/data/sqlite/`, version in `sqlite3.h` |
| SQLite in programs (`std.sqlite`) | The system's libsqlite3; each connection refuses `ATTACH`, `DETACH` and `VACUUM INTO`, loads no extensions and doesn't trust the schema |
| PostgreSQL client | The system's libpq, with its TLS library |
| C compiler and libc | The system's |
| The build image (`docker/`) | Alpine's GCC and musl, and the bundled SQLite. Programs built in it contain musl, and SQLite if they use it, so a cure reaches them with a new image and a new build |
| VS Code extension (`fastc-language.vsix`) | No runtime dependencies; packaged in the release workflow by vsce 3.9 and its npm dependencies, pinned with integrity hashes in `editors/vscode/packaging/package-lock.json` (build-time only, not shipped in the extension) |

Vulnerabilities in libpq, the TLS library, the C compiler or libc belong to
those projects; report them there. Tell us too if Fastc's use of them makes
the problem reachable.

Experimental and research features (see `docs/stability.md`, `compiler/`,
`crates/nir`, `experiments/`) are still in scope, but carry no stability
promise.

## Verifying a release

Each release archive has a SHA-256 file beside it, which detects
corruption but comes from the same place. Releases after v0.2.7 also have
a GitHub build attestation, signed by the release workflow:

```sh
gh attestation verify fastc-linux-x86_64.tar.gz --repo areeb-h/fastc
```

`FASTC_VERSION=vX.Y.Z FASTC_VERIFY=attestation sh install.sh` does the
same check and refuses to install without it. It needs the GitHub CLI
2.49.0 or later, signed in; with an older one, which has no
`gh attestation`, the installer says so and stops.
