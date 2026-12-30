---
title: Install
description: Install the Fastc compiler on Linux x86-64 with one script, check it, and set up your editor.
---
Fastc ships as one executable, `fastc`, for **Linux x86-64** (including **Windows via WSL 2**). It compiles your program to C and hands that to the system's C compiler, so you need GCC or Clang too. Releases are tested on Ubuntu 24.04.

:::warning Don't use it in production yet
Z27 is experimental. Code you write today may need changes with any version before 1.0, and it hasn't been proven where people, money or private data depend on it.
:::

## Install on Linux (x86-64)

The script downloads the release archive and its checksum from GitHub, compares them, and puts `fastc` in `~/.local/bin`:

```sh
$ curl -fsSLO https://raw.githubusercontent.com/areeb-h/fastc/v0.3.3/scripts/install.sh
$ FASTC_VERSION=v0.3.3 sh install.sh
$ export PATH="$HOME/.local/bin:$PATH"
```

The `export` line lasts for the current shell only. If `~/.local/bin` isn't on your `PATH`, the installer prints the line to add to your shell profile (`~/.bashrc`, `~/.zshrc` or `~/.profile`).

What the script does, read from [`scripts/install.sh`](https://github.com/areeb-h/fastc/blob/main/scripts/install.sh):

- It refuses any platform but Linux x86-64, and any `FASTC_VERSION` that isn't a release tag such as `v0.3.3`.
- It downloads `fastc-linux-x86_64.tar.gz` and its `.sha256`, and stops if the digest doesn't match.
- With `FASTC_VERIFY=attestation`, it also checks the build's GitHub attestation (releases after v0.2.7), which needs the GitHub CLI 2.49 or newer, signed in.
- `FASTC_BIN_DIR` installs somewhere other than `~/.local/bin`.
- It warns when another `fastc` comes first on your `PATH`, such as an older release or a `cargo install` in `~/.cargo/bin`.

## Install on Windows (via WSL 2)

Native Windows binaries are not built yet (the runtime and standard library shims use POSIX APIs today; a native Windows port is planned separately). On Windows 10/11, run Fastc inside Ubuntu 24.04 on WSL 2:

```powershell
wsl --install -d Ubuntu-24.04
```

Inside your Ubuntu WSL terminal, make sure GCC is installed (`sudo apt update && sudo apt install -y build-essential`) and run the same Linux install commands above.

## Install the VS Code extension

Each release attaches the packaged VS Code extension (`fastc-language.vsix`) and its `.sha256` checksum (plus a GitHub build attestation). To download, verify its checksum, and install it:

```sh
$ base="https://github.com/areeb-h/fastc/releases/download/v0.3.3"
$ curl -fLsS --proto '=https' -O "$base/fastc-language.vsix" -O "$base/fastc-language.vsix.sha256"
$ d=$(cut -d' ' -f1 fastc-language.vsix.sha256)
$ [ "$(sha256sum fastc-language.vsix | cut -d' ' -f1)" = "$d" ] && code --install-extension fastc-language.vsix
```

From WSL, `code --install-extension` installs the extension on VS Code's WSL side, where it finds `~/.local/bin/fastc` automatically. See [Editor support](../tools/editors.html) for settings and snippets.

## Or download the archive yourself

Get `fastc-linux-x86_64.tar.gz` from the [v0.3.3 release](https://github.com/areeb-h/fastc/releases/tag/v0.3.3), check it against the `.sha256` beside it, and put the `fastc` inside anywhere on your `PATH`.

## Check the installation

```sh
$ fastc --version
fastc 0.3.3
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
