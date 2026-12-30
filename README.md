<div align="center">

<a href="https://z27.dev"><picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/readme/banner-dark.svg">
<img src="docs/readme/banner-light.svg" width="560" alt="Z27. Native performance. Correctness by design.">
</picture></a>

A programming language that reads like a script, builds small native programs,
and finds your mistakes before your users do.

**[Try it in your browser](https://z27.dev)** · [Install](#install) · [Docs](https://z27.dev/docs/) · [Examples](examples/README.md) · [Roadmap](docs/roadmap.md)

[![Release v0.3.3](https://img.shields.io/badge/release-v0.3.3-0047ab)](https://github.com/areeb-h/fastc/releases/tag/v0.3.3)
[![Distribution](https://github.com/areeb-h/fastc/actions/workflows/distribution.yml/badge.svg?branch=main)](https://github.com/areeb-h/fastc/actions/workflows/distribution.yml)
[![Security](https://github.com/areeb-h/fastc/actions/workflows/security.yml/badge.svg?branch=main)](https://github.com/areeb-h/fastc/actions/workflows/security.yml)
[![License: Apache-2.0 WITH Swift-exception](https://img.shields.io/badge/license-Apache--2.0%20WITH%20Swift--exception-0047ab)](LICENSE)

</div>

> **Z27 is the new name of Fastc.** Until 0.4.0 the command is still `fastc`, files end in `.fc`, and this repository keeps its address.

## It won't let this one through

Somebody types `80a` as a port number. Many languages let the program run and fail later. Z27 won't build it, and says what to do.

<p align="center"><img src="docs/readme/caught.svg" width="640" alt="A program turns the text 80a into a port number and uses it. The compiler answers: error: expected int, found int?. help: it may be none: use ?, catch, if let or match."></p>

Add `catch 8080` and it runs: `port = "80a".to_int() catch 8080`.

- **No nulls and no forgotten errors.** If something can be missing or fail, you deal with it, or it doesn't build.
- **No garbage collector, and no memory rules to learn.** Memory is freed as soon as nobody needs it.
- **Money that adds up.** Exact decimals are part of the language, and you say how to round.
- **Secrets that stay secret.** A `Secret` can't be printed or logged, and is wiped from memory when you're done.

## Fast, with the numbers

<p align="center"><picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/readme/database-dark.svg">
<img src="docs/readme/database-light.svg" width="640" alt="Web requests that read a database, a second, more is better: Z27 180,556; Rust 95,034; Go 82,827.">
</picture></p>

<p align="center"><picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/readme/tasks-dark.svg">
<img src="docs/readme/tasks-light.svg" width="640" alt="Work to run 65,536 sleeping tasks, milliseconds of processor time, less is better, coming in 0.4.0: Z27 28; Rust 193; Go 300.">
</picture></p>

**And small:** Hello World is 23 KiB, a whole web server 201 KiB, and the installed compiler 11.4 MB.

**Not first at everything.** Rust reads JSON 1.6 times faster, and keeps those sleeping tasks in 12 MB where Z27 needs 29 and Go 194.

<details>
<summary>How this was measured</summary>

Our own tests on shared cloud machines, not guarantees.

- **Web requests:** 17 December 2026, code of 0.2.10, two processors, Go with Fiber, Rust with Axum. Results vary by about 20% between runs.
- **JSON:** 15 December 2026, code of 0.2.5, 20,000 orders.
- **Tasks:** 30 December 2026, the working code of 0.4.0, which you can't download yet; the least of repeated runs. Z27 and Rust on one core, Rust with tokio's `join!`; for Go 1.27, its best figure with one core or four. The programs are published with 0.4.0.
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
curl -fsSLO https://raw.githubusercontent.com/areeb-h/fastc/v0.3.3/scripts/install.sh &&
  FASTC_VERSION=v0.3.3 sh install.sh
export PATH="$HOME/.local/bin:$PATH"
```

Then write your first program, and run it:

```sh
echo 'fn main() = print("Hello")' > hello.fc
fastc run hello.fc
```

The installer checks the download's SHA-256. Set `FASTC_VERIFY=attestation` to also check, with GitHub's `gh`, that it was built here.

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

Z27 is **experimental**, and code you write today may need changes before 1.0.

| Yes | With care | Not yet |
| --- | --- | --- |
| Learning and side projects | Web servers and JSON | macOS, or Windows without WSL |
| Command-line tools | SQLite and PostgreSQL | A package registry |
| Small web services you can redo | Exact decimals and secrets | A promise that nothing breaks |

If you need these today, choose another language: **Rust** for a settled language and the fastest JSON, **Go** for its libraries and cloud tools, **Python** for data science.

Don't take our word for any of it. Every change compiles 512 small programs and compares their results, on Intel/AMD and ARM, with memory checks. The [level of every feature](docs/stability.md) and every [design decision](docs/adr) are in the open.

## Find your way

| | |
| --- | --- |
| **Learn** | [Docs](https://z27.dev/docs/) · [Examples](examples/README.md) · [Standard library](std/README.md) · [Language specification](docs/language-spec.md) |
| **Follow** | [Changelog](CHANGELOG.md) · [Roadmap](docs/roadmap.md) · [Self-hosting research](docs/adr/0071-self-hosting.md) |
| **Take part** | [Ask or report a bug](https://github.com/areeb-h/fastc/issues) · [Report a security problem privately](SECURITY.md) |

## License

[Apache-2.0 WITH Swift-exception](LICENSE). What you build is yours: the parts of Z27 inside your programs need no attribution. Copyright 2026 The Fastc contributors.
