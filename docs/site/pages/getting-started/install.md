---
title: Install
description: Install the Fastc compiler on Linux x86-64 with one script, check it, and set up your editor.
---
Fastc ships as one executable, `fastc`, for **Linux x86-64** (including **Windows via WSL 2**). It compiles your program to C and hands that to the system's C compiler, so you need GCC or Clang too. Releases are tested on Ubuntu 24.04.

:::warning Don't use it in production yet
Z27 is experimental. Code you write today may need changes with any version before 1.0, and it hasn't been proven where people, money or private data depend on it.
:::

## Install on Linux (x86-64)

```sh
$ curl -fsSL https://z27.dev/install | sh
```

That needs no `sudo`. It installs `fastc` in `~/.local/bin`, asks whether to add that folder to your `PATH`, and says so if you have no C compiler yet. It needs glibc 2.39 or later: Ubuntu 24.04, Debian 13, Fedora 40 or anything newer.

To update to a new version, run the same command again.

### What the script does

You can [read it](https://z27.dev/install) first; it's one short file.

- **It installs one exact file.** The SHA-256 of the release is written in the script. A download that differs is refused, and nothing is installed. Published releases can't be changed on GitHub either.
- **It runs nothing before that check,** and half a script does nothing: the first command is on its last lines.
- **It stays in your own folders.** It adds a program and, if you say yes, one line to your shell's profile.
- **It keeps the old version until the new one works.**

What it can't protect you from: somebody who controls z27.dev could change the script and the SHA-256 together. To check the file against GitHub's own record of the build instead, see [below](#check-where-the-file-comes-from).

### Options

Options go after `sh -s --`:

```sh
$ curl -fsSL https://z27.dev/install | sh -s -- --yes
```

| Option | What it does |
| --- | --- |
| `--yes` | Doesn't ask, and adds the folder to your `PATH` |
| `--no-path` | Doesn't ask, and leaves your `PATH` alone |
| `--uninstall` | Removes the program and the line for your `PATH`, after asking |
| `--help` | Lists the options |

Set `FASTC_BIN_DIR` for the `sh` to install somewhere else: `curl -fsSL https://z27.dev/install | FASTC_BIN_DIR=/opt/z27/bin sh`. Where there is no terminal to ask on, as in CI, it leaves your `PATH` alone unless you give `--yes`.

### Check where the file comes from

GitHub signs a record of which workflow built each release, and from which commit. With the [GitHub CLI](https://cli.github.com) 2.49 or later, signed in, the release's own installer checks it and stops if it doesn't match:

```sh
$ curl -fsSLO https://raw.githubusercontent.com/areeb-h/fastc/v0.3.4/scripts/install.sh
$ FASTC_VERSION=v0.3.4 FASTC_VERIFY=attestation sh install.sh
```

The same script installs any earlier version: put its tag in both lines.

## Install on Windows (via WSL 2)

Fastc doesn't run on Windows itself yet. On Windows 10 or 11, use Ubuntu 24.04 in WSL 2:

```powershell
wsl --install -d Ubuntu-24.04
```

In the Ubuntu terminal, install GCC with `sudo apt update && sudo apt install -y build-essential`, then run the Linux command above.

## Install the VS Code extension

Each release attaches the packaged VS Code extension (`fastc-language.vsix`) and its `.sha256` checksum (plus a GitHub build attestation). To download, verify its checksum, and install it:

```sh
$ base="https://github.com/areeb-h/fastc/releases/download/v0.3.4"
$ curl -fLsS --proto '=https' -O "$base/fastc-language.vsix" -O "$base/fastc-language.vsix.sha256"
$ d=$(cut -d' ' -f1 fastc-language.vsix.sha256)
$ [ "$(sha256sum fastc-language.vsix | cut -d' ' -f1)" = "$d" ] && code --install-extension fastc-language.vsix
```

From WSL, `code --install-extension` installs the extension on VS Code's WSL side, where it finds `~/.local/bin/fastc` automatically. See [Editor support](../tools/editors.html) for settings and snippets.

## Or download the archive yourself

Get `fastc-linux-x86_64.tar.gz` from the [v0.3.4 release](https://github.com/areeb-h/fastc/releases/tag/v0.3.4), check it against the `.sha256` beside it, and put the `fastc` inside anywhere on your `PATH`.

## Check the installation

```sh
$ fastc --version
fastc 0.3.4
$ fastc doctor
```

`fastc doctor` reports the compiler, the C compiler it will use (`CC`, default `cc`), `git` for git dependencies, the cache directory and the CPU target. It doesn't run the C compiler or test that the cache is writable.

## Building the compiler from source

The compiler is written in Rust. From a checkout of the repository:

```sh
$ cargo install --path crates/cli --no-default-features --locked --force
```

You don't need a checkout to write Fastc programs; the installed compiler carries its standard library, its examples and its reference (`fastc agent`) inside it, and works offline.

## Next

[Write your first program](first-program.html).
