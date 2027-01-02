---
title: Editors
description: The Visual Studio Code extension for Z27, and what other editors can use.
---
## Visual Studio Code

The Z27 extension, still called Fastc in VS Code, gives syntax highlighting, bracket matching, comments, indentation, snippets, Run and Check commands, formatting and diagnostics. It uses your installed compiler; it doesn't bundle one.

Releases after v0.2.10 attach the packaged extension, `fastc-language.vsix`, with its `.sha256` (and a GitHub build attestation). To download, verify its digest and install it:

```sh
$ base="https://github.com/areeb-h/fastc/releases/download/v0.3.4"
$ curl -fLsS --proto '=https' -O "$base/fastc-language.vsix" -O "$base/fastc-language.vsix.sha256"
$ d=$(cut -d' ' -f1 fastc-language.vsix.sha256)
$ [ "$(sha256sum fastc-language.vsix | cut -d' ' -f1)" = "$d" ] && code --install-extension fastc-language.vsix
```

From WSL on Windows, `code --install-extension` installs the extension on VS Code's WSL side, where it finds `~/.local/bin/fastc` automatically. When `code` is on `PATH`, `scripts/install.sh` also prints these exact commands after installing the compiler.

- **Compiler.** `fastc.compilerPath` defaults to `auto`: a workspace build, then `fastc` on `PATH`, then `~/.local/bin/fastc`. Click Fastc in the status bar to see which one is used.
- **Diagnostics** appear on open and save, from `fastc check --json-v1`. Set `fastc.liveDiagnostics` for checks of unsaved text (it uses `check-buffer`), or `fastc.checkOnSave` to false to turn checking off.
- **Formatting.** Format Document, or `editor.formatOnSave`, runs `fastc fmt` on a temporary copy of the buffer.
- **Snippets** include `fn`, `type`, `for`, `main`, `fail`, `iflet`, `test`, `testpanics`, `testproperty`, `sqlone`, `transaction`, `options` and `loginfo`.
- Completion and navigation aren't there yet.

The highlighting on these pages comes from the same rules as the extension's grammar.

## Other editors

- `fastc fmt FILE` formats; `--check` exits 1 when a file isn't formatted, `--stdout` prints the result.
- `fastc check FILE --json-v1` gives diagnostics with ranges, and `check-buffer` checks unsaved text: see [Diagnostics](diagnostics.html).
- `fastc lsp` is an experimental language server over stdio with diagnostics and keyword completion. The VS Code extension doesn't use it yet.
- The TextMate grammar is `editors/vscode/syntaxes/fastc.tmLanguage.json` in the repository.
