<div align="center">

# Z27

**Native performance. Correctness by design.**

*Z27 is the new name of Fastc. Until 0.4.0 the command (`fastc`), the files (`.fc`) and the repository keep the old one.*

An open-source, statically typed programming language that compiles through C to small native executables — with automatic ownership (no tracing garbage collector), exact fixed-point decimals, compiler-enforced secret zeroization, and offline tooling built for humans and AI coding assistants.

[Website](https://fastc-native-lab.vercel.app) · [Documentation](https://fastc-native-lab.vercel.app/docs/) · [1-Page Agent Cheat Sheet](docs/agent-cheatsheet.md) · [For AI Agents (`llms.txt`)](llms.txt) · [Releases](https://github.com/areeb-h/fastc/releases) · [Security](SECURITY.md)

[![Distribution](https://github.com/areeb-h/fastc/actions/workflows/distribution.yml/badge.svg?branch=main)](https://github.com/areeb-h/fastc/actions/workflows/distribution.yml)
[![Security Gate](https://github.com/areeb-h/fastc/actions/workflows/security.yml/badge.svg?branch=main)](https://github.com/areeb-h/fastc/actions/workflows/security.yml)
![Release: v0.3.3](https://img.shields.io/badge/release-v0.3.3-0047ab)
![Status: experimental](https://img.shields.io/badge/status-experimental-orange)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)

</div>

---

## Meet Fastc

```fastc
type Entry(account: str, amount: decimal[18, 2])

fn main() {
    entries = [
        Entry(account: "checking", amount: 1250.00d),
        Entry(account: "payroll",  amount: -410.25d),
        Entry(account: "checking", amount: 89.50d)
    ]
    mut balances: {str: decimal[18, 2]} = {}
    for e in entries {
        prev = balances.get(e.account) catch 0.00d
        balances[e.account] = (prev + e.amount).fit(18, 2)
    }
    for (acct, bal) in balances.pairs().sort_by(p => p.0) {
        print("{acct}: {bal}")
    }
}
```

Output: `checking: 1339.50` then `payroll: -410.25`.

- **Readable & checked:** type inference, records, sum types, exhaustive `match`, typed failures (`fails` / `fail` / `catch`), generics, interfaces, and inline unit and property tests.
- **Safe, exact math:** checked integer overflow, strict IEEE 754 floats (`-ffp-contract=off`), and exact fixed-point `decimal[P, S]` (1–38 digits) with compile-time precision widening and explicit rounding modes (`HalfEven`, `Down`, `Up`, …).
- **Security by construction:** `Secret[T]` prevents accidental printing, logging, JSON encoding, or `==` comparisons and zeroes stack and heap memory on drop, resize, error propagation, `region` exit, and cancellation via an un-eliminable barrier.
- **Small native binaries, zero GC pauses:** compiles through GCC or Clang with no language VM or tracing garbage collector (`23 KiB` Hello World, `201 KiB` stripped HTTP server).
- **Full-stack & batteries included:** formatter, test runner, OpenAPI/log extractors, deterministic `std.par` parallelism, HTTP routes, JSON, SQLite/PostgreSQL `sql { … }` checked against migrations, and a VS Code extension.

---

## Why Fastc needs no tracing garbage collector

Go and Python run a background garbage collector because arbitrary mutable pointers can form reference cycles. Fastc avoids tracing GC by combining four mechanisms:

1. **Value semantics with copy-on-write (COW):** records, strings, arrays and maps behave as independent values forming acyclic trees. Because a value cannot point back to itself, deterministic reference counting frees every allocation the instant its last owner leaves scope — there are no reference cycles to trace.
2. **Compiler static ownership elision:** the compiler removes most reference-count traffic automatically — proving read-only loops need no snapshot, moving values at their last use, fusing `filter`/`map` pipelines into a single loop, and reusing unique buffers in place. Inspect every decision with `fastc explain resources app.fc --facts`.
3. **Scoped `region` arenas & `Block[T]`:** `region` blocks allocate into an arena freed in O(1) on exit with compile-time escape checks; `std.memory.Block[T]` provides uncounted linearly owned buffers for systems code.
4. **Deterministic destruction for secrets:** immediate cleanup lets the compiler wipe `Secret[T]` buffers deterministically on drop, resize, error, and cancellation — something a tracing GC cannot guarantee.

### Honest comparison

| Language | Memory management | Pause & memory predictability | Ergonomics | Where it wins today |
| --- | --- | --- | --- | --- |
| **Fastc** | Value semantics + COW + compiler elision + `region` arenas & `Block[T]` | No tracing GC pauses; immediate cleanup and deterministic `Secret[T]` zeroization | Reads like a script; no lifetime annotations or manual `free` | Small predictable binaries, safe exact math, deterministic secrets, script-like readability |
| **Go** | Concurrent mark-and-sweep tracing GC with write barriers | Sub-millisecond GC pauses, higher heap headroom (often 1.5–2× live data), non-deterministic finalization | Direct pointer sharing and cyclic graphs; goroutines built in | Mature cloud ecosystem, goroutines/channels, cross-compilation, direct cyclic pointer graphs |
| **Python** | Reference counting + cyclic tracing GC (CPython) | Per-object boxing overhead and cyclic GC scans; interpreter required | Zero compile step, interactive REPL, rapid prototyping | Unmatched scientific, data-science, ML and scripting ecosystems |
| **Rust** | Compile-time ownership, lifetimes & borrow checking (RAII) | Zero runtime overhead, deterministic `Drop`, smallest memory footprint | Steeper learning curve (lifetimes, `Rc`/`RefCell`, explicit borrows) | Mature `Stable` ecosystem, zero-overhead arbitrary graph mutation, fastest JSON decode (1.6× Fastc in Dec 15 benchmark) |

> **Trade-offs:** Fastc's acyclic value model eliminates tracing GC and lifetime annotations, but cyclic graphs are modeled with integer indices (arenas/tables) rather than raw self-referential pointers, and mutating a value that is still referenced elsewhere copies on write.

---

## Get started

**[Download v0.3.3](https://github.com/areeb-h/fastc/releases/tag/v0.3.3)** · Linux x86-64 (Ubuntu 24.04) · Windows via WSL 2

Requires GCC or Clang (`gcc --version`).

### Linux x86-64

```sh
curl -fsSLO https://raw.githubusercontent.com/areeb-h/fastc/v0.3.3/scripts/install.sh &&
  FASTC_VERSION=v0.3.3 sh install.sh
export PATH="$HOME/.local/bin:$PATH"
fastc --version
```

The installer verifies the release archive's SHA-256 digest (set `FASTC_VERIFY=attestation` to also verify the GitHub build attestation). Add `export PATH="$HOME/.local/bin:$PATH"` to your `~/.bashrc`, `~/.zshrc` or `~/.profile` so new shells find `fastc`.

### Windows (via WSL 2)

Native Windows binaries are planned for a future milestone; today Fastc runs natively on Windows 10/11 inside **WSL 2 (Ubuntu 24.04)**:

```powershell
# In PowerShell (Administrator, once):
wsl --install -d Ubuntu-24.04
```

Then open **Ubuntu 24.04**, install `gcc` if needed (`sudo apt-get update && sudo apt-get install -y gcc curl`), and run the Linux commands above.

### VS Code extension (optional, SHA-256 verified)

Each release attaches `fastc-language.vsix` (syntax highlighting, snippets, check-on-save diagnostics, formatting, Run/Check commands) with its `.sha256` digest. Run this in Linux — or inside your WSL 2 terminal (which installs straight onto VS Code's WSL side):

```sh
base="https://github.com/areeb-h/fastc/releases/download/v0.3.3"
curl -fLsS --proto '=https' -O "$base/fastc-language.vsix" -O "$base/fastc-language.vsix.sha256"
d=$(cut -d' ' -f1 fastc-language.vsix.sha256)
[ "$(sha256sum fastc-language.vsix | cut -d' ' -f1)" = "$d" ] && code --install-extension fastc-language.vsix
```

### Run your first program

Save as `main.fc`:

```fastc
fn main() {
    print("Hello, Fastc!")
}
```

```sh
fastc check main.fc --json-v1   # static check with structured diagnostics
fastc run main.fc               # compile & run
fastc build main.fc -o hello    # produce a standalone native executable
```

[Building the compiler from source](docs/implementation-history.md) · [Full installation guide](https://fastc-native-lab.vercel.app/docs/v0.3.3/getting-started/install.html)

---

## Small by design

| Metric | Measured (`v0.3.1`; 0.3.2 and 0.3.3 are security releases) |
| --- | ---: |
| Compiler download (`.tar.gz`) | 4.63 MB |
| Installed compiler | 11.37 MB |
| Shared runtime cache | 563.66 KiB |
| Hello World executable | 22.84 KiB |
| HTTP server, stripped (`plain.fc`, GCC) | 200.70 KiB |
| Full HTTP + JSON + SQLite app, stripped (`todo_server.fc`, GCC) | 297.13 KiB |
| Cold sample build | 1.370 s |
| Warm sample build | 61.25 ms |

Ubuntu 24.04 x86-64, GCC 13.3, release `v0.3.1` (revision `6ef089d`). Excludes the system C toolchain.
[Release footprint.json](https://github.com/areeb-h/fastc/releases/download/v0.3.1/footprint.json) · [Release build](https://github.com/areeb-h/fastc/actions/runs/51868520384) · [HTTP qualification](bench/http/exit-results.md)

---

## Built for AI coding assistants

Most models have little training data on Fastc, so the compiler ships everything an agent needs offline — engineered so even small, fast models can write verified systems without guessing syntax:

- **`fastc agent cheatsheet`** — compact 4.4 KB (~1,100-token) one-page card with the 5-step loop, 20 do-not-write / write-instead rules, a tested mini-system, and a task-to-recipe picker.
- **`fastc agent recipe NAME > app.fc`** — 26 complete, compiler-checked, tested scaffolds (`library_api`, `secure_ledger`, `invoice`, `transfer`, `parallel_stats`, `cli_options`, `route_tests`, …).
- **`fastc check app.fc --json-v1`** — machine-readable diagnostics that catch cross-language habits (`//`, `let mut`, `struct`, `enum`, `try`, `elif`, `->` lambdas, `.length`, `import std.foo.Bar`) and return the exact Fastc fix in `help`.
- **`fastc docs std.MODULE --json`** & **`fastc capabilities --json`** — authoritative API signatures and stability levels.

Paste this prompt into any coding assistant:

```text
Use Fastc. Read https://raw.githubusercontent.com/areeb-h/fastc/main/llms.txt,
run `fastc agent cheatsheet` and pick the closest scaffold with `fastc agent recipes`.
After every edit, run `fastc check app.fc --json-v1` and fix diagnostics until status is ok,
then run `fastc test app.fc` and `fastc run app.fc` to verify behavior.
```

---

## Explore documentation & examples

| Resource | Description |
| --- | --- |
| [Documentation site](https://fastc-native-lab.vercel.app/docs/) | Organized guides, language reference, stdlib APIs, and searchable examples |
| [Examples index](examples/README.md) | Domain-grouped runnable examples (finance, security, web, SQL, parallelism, systems) |
| [1-Page Agent Cheat Sheet](docs/agent-cheatsheet.md) | Compact syntax, anti-pattern table and recipe picker |
| [Full Agent Guide](docs/agent-quickstart.md) | Complete offline reference printed by `fastc agent` |
| [Language Specification](docs/language-spec.md) | Formal language semantics |
| [Standard Library](std/README.md) | All 21 built-in modules |
| [Stability & Feature Matrix](docs/stability.md) | Preview, Experimental, In progress, and Not available contracts |
| [Engineering Roadmap](docs/engineering-roadmap.md) | Architecture and next milestones |
| [Changelog](CHANGELOG.md) | Complete release history |

---

## Project status

Fastc is **experimental** and under active development (`42 of 72` language features are **Preview**; `26` features and `19 of 21` std modules are **Experimental**; nothing is `Stable` yet). The shipped compiler is written in Rust; self-hosting is an active research track ([ADR 0071](docs/adr/0071-self-hosting.md)) verified in CI under `compiler/`.

Verified on every commit with **512 golden test programs** (including release AddressSanitizer), **965 Rust compiler tests**, **26 tested recipes**, **131 ADRs**, and both **x86-64** and **AArch64** CI gates.

Contributions, reproducible benchmarks, and bug reports are welcome: [Open an issue](https://github.com/areeb-h/fastc/issues).

---

## License

Fastc is licensed under the [Apache License 2.0](LICENSE) with the [Runtime Library Exception](LICENSE). Programs you compile with Fastc are yours: the runtime and standard library code embedded in them may be redistributed without attribution. Copyright 2026 The Fastc contributors.
