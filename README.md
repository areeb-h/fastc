<div align="center">

# Fastc

**Less overhead. More possibilities.**

An expressive, native-compiled programming language with checked types,
automatic ownership and tooling designed for humans and AI agents.

[Website](https://fastc-native-lab.vercel.app) · [For AI agents](llms.txt) · [Language guide](docs/agent-quickstart.md) · [Specification](docs/language-spec.md) · [Releases](https://github.com/areeb-h/fastc/releases)

[![Distribution](https://github.com/areeb-h/fastc/actions/workflows/distribution.yml/badge.svg?branch=main)](https://github.com/areeb-h/fastc/actions/workflows/distribution.yml)
![Status: experimental](https://img.shields.io/badge/status-experimental-orange)

</div>

## Meet Fastc

```text
type Expense(category: str, amount: int)

fn main() {
    expenses = [
        Expense(category: "food", amount: 25),
        Expense(category: "travel", amount: 40)
    ]
    total = expenses.map(it.amount).sum()
    print("Total: {total}")
}
```

Fastc compiles through C to native executables. Its compiler manages ownership,
checks arithmetic and bounds, and exposes resource decisions through inspection tools.

- **Expressive:** records, sum types, pattern matching and typed failures.
- **Native:** optimized executables without a language VM or tracing garbage collector.
- **Resource-aware:** value semantics, copy-on-write and compiler-checked ownership.
- **Inspectable:** embedded documentation, diagnostics and semantic tooling.
- **Practical:** experimental HTTP, JSON, SQL checked against your schema (SQLite, and PostgreSQL),
  UUIDs, time and clocks, command-line options and native interoperability.

## Get started

**[Download v0.2.7](https://github.com/areeb-h/fastc/releases/tag/v0.2.7)** · Linux x86-64

On Ubuntu 24.04 with GCC or Clang:

```sh
curl -fsSLO https://raw.githubusercontent.com/areeb-h/fastc/v0.2.7/scripts/install.sh
FASTC_VERSION=v0.2.7 sh install.sh
export PATH="$HOME/.local/bin:$PATH"
```

The `export` line lasts for the current shell only. If `~/.local/bin` is not on your PATH, the installer prints the line to add to your shell profile (`~/.bashrc`, `~/.zshrc` or `~/.profile`) so new shells find `fastc`.

[Compiler contributor instructions](docs/implementation-history.md).

Create `main.fc`:

```text
fn main() {
    print("Hello, Fastc!")
}
```

```sh
fastc run main.fc
fastc build main.fc -o hello
```

## Small by design

<!-- TODO(v0.2.7 footprint): replace these figures, the release line below and the build evidence link with v0.2.7's footprint.json; until then they are v0.2.6's measurements. -->

| Metric | Measured |
| --- | ---: |
| Compiler download | 3.69 MB |
| Installed compiler | 8.88 MB |
| Hello World executable | 22.04 KiB |
| Shared runtime cache | 376.74 KiB |
| Cold sample build | 1.06 s |
| Warm sample build | 51.77 ms |

Linux x86-64, Ubuntu 24.04, GCC 13.3, release v0.2.6, revision `0b9f8c3`.
One cold/warm sample; excludes the system C toolchain.
[Build evidence](https://github.com/areeb-h/fastc/actions/runs/49600456151) ·
[HTTP qualification](https://github.com/areeb-h/fastc/blob/main/bench/http/exit-results.md)

## Building with an AI agent

Coding agents usually know little about Fastc, so the compiler teaches them.
Point an agent at [`llms.txt`](llms.txt), or give it this instruction:

```text
Use Fastc. Read https://raw.githubusercontent.com/areeb-h/fastc/main/llms.txt,
run `fastc agent` and treat it as the authority on syntax. After every edit, run
`fastc check app.fc --json-v1` and fix diagnostics until status is ok, then run
the program and verify its output.
```

`fastc agent` prints the complete reference for the installed version, offline.
`fastc capabilities --json`, `fastc docs RECEIVER --json` and `fastc examples`
report what exists, and `--json-v1` diagnostics list valid alternatives when a
guess is wrong.

## Explore

| Resource | Description |
| --- | --- |
| [Language guide](docs/agent-quickstart.md) | Syntax, examples and compiler commands |
| [Language specification](docs/language-spec.md) | Language semantics |
| [Standard library](std/) | Available modules |
| [Feature matrix](docs/feature-matrix.md) | Implemented and planned capabilities |
| [Stability](docs/stability.md) | Experimental, preview and stable contracts |
| [Engineering roadmap](docs/engineering-roadmap.md) | Development direction |
| [Implementation history](docs/implementation-history.md) | Detailed milestone notes |
| [Principles](docs/principles.md) | Engineering charter |

## Project status

Fastc is under active development. The compiler is currently written in Rust;
self-hosting is a development direction ([ADR 0071](docs/adr/0071-self-hosting.md)):
`compiler/` holds Fastc ports of the lexer, parser, diagnostics, formatter,
module loader, symbol resolution and part of the type checker, each checked
against the Rust one in the gate and not yet used by the shipped compiler.
APIs and syntax may change.
Contributions, reproducible benchmarks and bug reports are welcome.

[Report an issue](https://github.com/areeb-h/fastc/issues) · [Explore the source](https://github.com/areeb-h/fastc)

## License

Fastc is licensed under the [Apache License 2.0](LICENSE) with the
[Runtime Library Exception](LICENSE). Programs you compile with Fastc are
yours: the runtime and standard library code embedded in them may be
redistributed without attribution. Copyright 2026 The Fastc contributors.
