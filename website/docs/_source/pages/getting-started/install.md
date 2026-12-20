---
title: Install
description: Install the Fastc compiler on Linux x86-64 with one script, check it, and set up your editor.
---
Fastc ships as one executable, `fastc`, for **Linux x86-64**. It compiles your program to C and hands that to the system's C compiler, so you need GCC or Clang too. Releases are tested on Ubuntu 24.04.

## Install with the script

The script downloads the release archive and its checksum from GitHub, compares them, and puts `fastc` in `~/.local/bin`:

```sh
$ curl -fsSLO https://raw.githubusercontent.com/areeb-h/fastc/v0.2.12/scripts/install.sh
$ FASTC_VERSION=v0.2.12 sh install.sh
$ export PATH="$HOME/.local/bin:$PATH"
```

The `export` line lasts for the current shell only. If `~/.local/bin` isn't on your `PATH`, the installer prints the line to add to your shell profile (`~/.bashrc`, `~/.zshrc` or `~/.profile`).

What the script does, read from [`scripts/install.sh`](https://github.com/areeb-h/fastc/blob/main/scripts/install.sh):

- It refuses any platform but Linux x86-64, and any `FASTC_VERSION` that isn't a release tag such as `v0.2.12`.
- It downloads `fastc-linux-x86_64.tar.gz` and its `.sha256`, and stops if the digest doesn't match.
- With `FASTC_VERIFY=attestation`, it also checks the build's GitHub attestation (releases after v0.2.7), which needs the GitHub CLI 2.49 or newer, signed in.
- `FASTC_BIN_DIR` installs somewhere other than `~/.local/bin`.
- It warns when another `fastc` comes first on your `PATH`, such as an older release or a `cargo install` in `~/.cargo/bin`.

## Or download the archive yourself

Get `fastc-linux-x86_64.tar.gz` from the [v0.2.12 release](https://github.com/areeb-h/fastc/releases/tag/v0.2.12), check it against the `.sha256` beside it, and put the `fastc` inside anywhere on your `PATH`.

## Check the installation

```sh
$ fastc --version
fastc 0.2.12
$ fastc doctor
```

`fastc doctor` reports the compiler, the C compiler it will use (`CC`, default `cc`), `git` for git dependencies, the cache directory and the CPU target. It doesn't run the C compiler or test that the cache is writable.

## Editor support

The VS Code extension adds highlighting, formatting, Run and Check commands and diagnostics from the compiler. Releases after v0.2.10 attach `fastc-language.vsix`; see [Editor support](../tools/editors.html).

## Building the compiler from source

The compiler is written in Rust. From a checkout of the repository:

```sh
$ cargo install --path crates/cli --no-default-features --locked --force
```

You don't need a checkout to write Fastc programs; the installed compiler carries its standard library, its examples and its reference (`fastc agent`) inside it, and works offline.

## Next

[Write your first program](first-program.html).
