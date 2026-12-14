<div align="center">

# Fastc

**Less overhead. More possibilities.**

An expressive, native-compiled programming language with checked types,
automatic ownership and tooling designed for humans and AI agents.

[Website](https://fastc-native-lab.vercel.app) · [Language guide](docs/agent-quickstart.md) · [Specification](docs/language-spec.md) · [Releases](https://github.com/areeb-h/fastc/releases)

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
- **Practical:** experimental HTTP, JSON, SQLite and native interoperability.

## Get started

**[Download v0.1.0-preview.1](https://github.com/areeb-h/fastc/releases/tag/v0.1.0-preview.1)** · Linux x86-64 · 2.33 MB

On Ubuntu 24.04 with GCC or Clang:

```sh
curl -fsSLO https://raw.githubusercontent.com/areeb-h/fastc/v0.1.0-preview.1/scripts/install.sh
FASTC_VERSION=v0.1.0-preview.1 sh install.sh
export PATH="$HOME/.local/bin:$PATH"
```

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

| Metric | Measured |
| --- | ---: |
| Compiler download | 2.33 MB |
| Installed compiler | 5.62 MB |
| Hello World executable | 25.66 KiB |
| Shared runtime cache | 286.34 KiB |
| Cold sample build | 1.69 s |
| Warm sample build | 39.25 ms |

Linux x86-64, Ubuntu 24.04, GCC 13.3, revision `48ade43`.
One cold/warm sample; excludes the system C toolchain.
[Build evidence](https://github.com/areeb-h/fastc/actions/runs/49244694978) ·
[HTTP qualification](https://github.com/areeb-h/fastc/blob/main/bench/http/exit-results.md)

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
self-hosting is a development direction. APIs and syntax may change.
Contributions, reproducible benchmarks and bug reports are welcome.

[Report an issue](https://github.com/areeb-h/fastc/issues) · [Explore the source](https://github.com/areeb-h/fastc)
