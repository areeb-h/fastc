<h1 align="center">
<a href="https://z27.dev"><picture>
<source media="(max-width: 600px)" srcset="docs/readme/hero-phone.svg">
<img src="docs/readme/hero-wide.svg" width="100%" alt="Z27. Native performance. Correctness by design. A program uses the text 80a as a port number, and the compiler refuses it: expected int, found int?. It may be none: use ?, catch, if let or match.">
</picture></a>
</h1>

<p align="center">
<a href="https://z27.dev"><b>Try it in your browser</b></a> &nbsp;·&nbsp;
<a href="#install">Install</a> &nbsp;·&nbsp;
<a href="https://z27.dev/docs/">Docs</a> &nbsp;·&nbsp;
<a href="examples/README.md">Examples</a> &nbsp;·&nbsp;
<a href="docs/roadmap.md">Roadmap</a>
</p>

<p align="center">
<a href="https://github.com/areeb-h/fastc/releases/tag/v0.3.3"><img src="docs/readme/badge-release.svg" alt="Release v0.3.3"></a>
<a href="https://github.com/areeb-h/fastc/actions/workflows/security.yml"><img src="https://github.com/areeb-h/fastc/actions/workflows/security.yml/badge.svg?branch=main" alt="Security checks"></a>
<a href="LICENSE"><img src="docs/readme/badge-license.svg" alt="License: Apache-2.0 WITH Swift-exception"></a>
</p>

> [!WARNING]
> **Don't use Z27 in production yet.** Z27 is experimental. Code you write today may need changes with any version before 1.0, and it hasn't been proven where people, money or private data depend on it.

> **Z27 is the new name of Fastc.** Until 0.4.0 the command is still `fastc`, files end in `.fc`, and this repository keeps its address.

## Mistakes stop here

The program above has a mistake: `80a` isn't a number. Many languages would run it and fail later. Z27 won't build it, and says what to do. Write `"80a".to_int() catch 8080` and it runs.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/readme/cards-phone-dark.svg">
<source media="(max-width: 600px)" srcset="docs/readme/cards-phone-light.svg">
<source media="(prefers-color-scheme: dark)" srcset="docs/readme/cards-wide-dark.svg">
<img src="docs/readme/cards-wide-light.svg" width="100%" alt="Nothing forgotten: if a value can be missing or a step can fail, you deal with it, or it doesn't build. No garbage collector, and no memory rules to learn: memory is freed as soon as nobody needs it. Money that adds up: exact decimals are part of the language, and you say how to round. Secrets that stay secret: they can't be printed or logged, and they're wiped from memory when you're done.">
</picture>

## Fast and small

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/readme/numbers-phone-dark.svg">
<source media="(max-width: 600px)" srcset="docs/readme/numbers-phone-light.svg">
<source media="(prefers-color-scheme: dark)" srcset="docs/readme/numbers-wide-dark.svg">
<img src="docs/readme/numbers-wide-light.svg" width="100%" alt="Web requests with a database, a second, more is better: Z27 180,556, Rust 95,034, Go 82,827. Plain web requests: Z27 285,486, Rust 248,509, Go 190,399. Running 65,536 sleeping tasks, in 0.4.0, milliseconds of work, less is better: Z27 28, Rust 193, Go 300. Reading JSON, milliseconds, Rust wins: Z27 26.01, Rust 16.09, Go 75.68. Hello World is 23 KiB, a whole web server 201 KiB, the installed compiler 11.4 MB.">
</picture>

<details>
<summary>How this was measured</summary>

Our own tests on shared cloud machines, not guarantees.

- **Web requests:** 17 December 2026, code of 0.2.10, two processors, Go with Fiber, Rust with Axum. Results vary by about 20% between runs.
- **JSON:** 15 December 2026, code of 0.2.5, 20,000 orders.
- **Tasks:** memory is where Rust wins: 12 MB, against 29 for Z27 and 194 for Go. 30 December 2026, the working code of 0.4.0, which you can't download yet; the least of repeated runs. Z27 and Rust on one core, Rust with tokio's `join!`; for Go 1.27, its best figure with one core or four. The programs are published with 0.4.0.
- **Sizes:** built with 0.3.1 and GCC 13.3 on Ubuntu 24.04 x86-64; the web server is stripped. GCC or Clang, which building needs, isn't counted.

[Methods and full reports](docs/performance)

</details>

## A little more of it

```fastc
type Order(coffee: str, cups: int, price: decimal[6, 2])

fn total(orders: [Order]) -> decimal[9, 2] =
    orders.map(it.price * it.cups).sum().fit(9, 2)

test "the bill adds up" {
    assert total([Order("espresso", 2, 2.50d), Order("latte", 1, 4.20d)]) == 9.20d
}

fn main() {
    orders = [
        Order("espresso", 2, 2.50d),
        Order("flat white", 3, 4.20d),
    ]
    for o in orders {
        print("{o.cups} x {o.coffee:<12}{o.price:>6}")
    }
    print("total {total(orders):>18}")
}
```

```text
2 x espresso      2.50
3 x flat white    4.20
total              17.60
```

Web servers, JSON, SQLite, PostgreSQL, tests, a formatter and editor support come in the same download. [See more examples](examples/README.md).

## Install

Linux on Intel or AMD (tested on Ubuntu 24.04), with GCC or Clang:

```sh
curl -fsSL https://z27.dev/install | sh
```

Open a new terminal, write your first program and run it:

```sh
echo 'fn main() = print("Hello")' > hello.fc
fastc run hello.fc
```

No `sudo`. [The script](https://z27.dev/install) installs one exact file and refuses any other, and it asks before it touches your `PATH`. [How to check GitHub's record of the build, update or uninstall](https://z27.dev/docs/getting-started/install).

<details>
<summary>On Windows</summary>

Use WSL 2. Once, in PowerShell as administrator:

```powershell
wsl --install -d Ubuntu-24.04
```

Open Ubuntu, run `sudo apt-get update && sudo apt-get install -y gcc curl`, then the commands above.

</details>

<details>
<summary>VS Code extension</summary>

Colours, snippets, errors as you save, formatting and a Run command:

```sh
base="https://github.com/areeb-h/fastc/releases/download/v0.3.3"
curl -fLsS --proto '=https' -O "$base/fastc-language.vsix" -O "$base/fastc-language.vsix.sha256"
d=$(cut -d' ' -f1 fastc-language.vsix.sha256)
[ "$(sha256sum fastc-language.vsix | cut -d' ' -f1)" = "$d" ] && code --install-extension fastc-language.vsix
```

</details>

macOS and Windows without WSL aren't supported yet. [Full installation guide](https://z27.dev/docs/v0.3.3/getting-started/install.html) · [Build it from source](docs/implementation-history.md)

## Ship it in Docker

A server is one program, so its image needs nothing else. The same JSON server, each in an empty image:

| | Image to download | Memory after 3,000 requests |
| --- | ---: | ---: |
| **Z27** | **111 kB** | 2.0 MiB |
| **Rust**, axum, built for size | 442 kB | **1.1 MiB** |
| **Go**, net/http | 2.86 MB | 6.9 MiB |

With SQLite built in, a Z27 to-do API is 564 kB. [The Dockerfile, step by step](https://z27.dev/docs/v0.3.3/guides/docker.html) · [How this was measured](bench/docker/README.md)

## Give it to your AI assistant

Models have seen little of a new language, so the compiler teaches them: a one-page guide, 26 tested programs to start from, and errors that say how to fix the mistake. Paste this:

```text
Use Z27, whose command is still called fastc. Read https://raw.githubusercontent.com/areeb-h/fastc/main/llms.txt,
run `fastc agent cheatsheet` and pick the closest program with `fastc agent recipes`.
After every edit, run `fastc check app.fc --json-v1` and fix what it reports until status is ok,
then run `fastc test app.fc` and `fastc run app.fc`.
```

[One-page guide](docs/agent-cheatsheet.md) · [Full guide](docs/agent-quickstart.md) · [`llms.txt`](llms.txt)

## Is it for you yet?

**Not for production.** Z27 is experimental, and code you write today may need changes before 1.0.

| Yes | To try out, not for production | Not yet |
| --- | --- | --- |
| Learning and side projects | Web servers and JSON | Production systems |
| Command-line tools | SQLite and PostgreSQL | macOS, or Windows without WSL |
| Small web services you can redo | Exact decimals and secrets | A package registry |

If you need these today, choose another language: **Rust** for a settled language and the fastest JSON, **Go** for its libraries and cloud tools, **Python** for data science.

**How secure is it?** Safer by design than C, and not proven enough for anything important. Nobody outside the project has audited it; the reviews so far were done by AI agents, and the last two releases fixed security faults. [The honest long answer](https://z27.dev/docs/v0.3.3/reference/security.html)

Don't take our word for any of it. Every change compiles 512 small programs and compares their results, on Intel/AMD and ARM, with memory checks. The [level of every feature](docs/stability.md) and every [design decision](docs/adr) are in the open.

## Find your way

- **Learn:** [Docs](https://z27.dev/docs/) · [Examples](examples/README.md) · [Standard library](std/README.md) · [Language specification](docs/language-spec.md)
- **Follow:** [Changelog](CHANGELOG.md) · [Roadmap](docs/roadmap.md) · [Self-hosting research](docs/adr/0071-self-hosting.md)
- **Take part:** [Ask or report a bug](https://github.com/areeb-h/fastc/issues) · [Report a security problem privately](SECURITY.md)

## License

**Z27 is free, for private and commercial use, and what you build with it is yours.**

| You want to | |
|---|---|
| Sell or give away programs made with Z27 | Yes, under any licence you like. No credit to Z27 needed |
| Use Z27 at work, change it, or sell it | Yes |
| Pass on Z27 itself, changed or not | Yes. Keep the licence and notices with it, and say which files you changed |
| Use the name and logo for a changed Z27 | Please [pick another name](TRADEMARKS.md) |
| Get a warranty | No. It comes as it is |

This is a summary. What counts is the licence: [Apache-2.0 with the Runtime Library Exception](LICENSE) (`Apache-2.0 WITH Swift-exception`). Parts by others are in the [third-party notices](THIRD-PARTY-NOTICES.md). Copyright 2026 The Z27 contributors.
