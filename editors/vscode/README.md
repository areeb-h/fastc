# Fastc for Visual Studio Code

Open .fc files with native syntax highlighting, bracket matching, comments,
indentation, and Run / Check commands. The extension uses your installed
compiler, not a bundled executable.

Releases after Fastc v0.2.10 attach the packaged extension,
`fastc-language.vsix`, with its `.sha256` (and a GitHub build attestation).
When VS Code's `code` command is on PATH, `scripts/install.sh` prints the
two commands that download it, check it against its digest and install it;
it installs nothing itself. From WSL, `code --install-extension` installs it
on VS Code's WSL side, where the Linux compiler is.

To package it yourself from this directory, with the pinned vsce 3.9 and its
dependencies from `packaging/package-lock.json` (each checked against its
integrity hash, no install scripts run), as the release workflow does:

```sh
npm ci --prefix packaging --ignore-scripts --omit=optional
packaging/node_modules/.bin/vsce package
code --install-extension fastc-language-0.18.0.vsix
```

If fastc is in none of the places `auto` searches (below), set
fastc.compilerPath to the compiler's path.

The extension's version follows Fastc's: each Fastc release ships with an
extension version of its own, and `test/version.test.js` fails when
Cargo.toml's version has no `## X.Y.Z (with Fastc A.B.C)` section at the
top of CHANGELOG.md for package.json's version.

Use the editor Run button or the command palette (Fastc: Run Current File,
Fastc: Check Current File). Diagnostics appear in the task terminal.
Use Format Document (Shift+Alt+F on Windows/Linux), or enable editor.formatOnSave for Fastc. Formatting uses a temporary copy of the current buffer, including unsaved changes, and never rewrites the original file directly. Completion and navigation are future work.

Italic, bold or "hand-drawn" looking code comes from your color theme and font, not from this extension: the grammar only names scopes (`comment`, `keyword`, `string`, …) and sets no styles, and its two themes (Carbon and Porcelain) set colors only. To change it, pick another theme or font, or override the style for a scope with `editor.tokenColorCustomizations` (`textMateRules` with `"fontStyle": ""`).

Fastc provides light and dark language file icons. File icon themes may override these icons. Editor defaults are language-specific and can be overridden in user settings.

Compiler diagnostics appear on open and save for the checked file, using the v1 JSON interface. Unsaved edits clear stale diagnostics. Enable `fastc.liveDiagnostics` for debounced checks of unsaved entry buffers (requires a compiler with `check-buffer`). Imported modules are read from disk, from the project's folder (the nearest with `fastc.toml`), so a file in a subfolder resolves its imports as the project's build does; diagnostics in other files are not published. Live checking is opt-in pending validation. Set `fastc.checkOnSave` to false to disable automatic checks. Snippets: `fn`, `type`, `for`, `main`, `fail`, `fnfails`, `fordo`, `ifthen`, `fnexpr`, `iflet`, `forpair`, `test`, `testpanics`, `testproperty` (tests are experimental, ADR 0052; property tests ADR 0101; `assert` is highlighted).

Compiler selection defaults to `auto`: workspace debug build, release build, then `fastc` on PATH, then `~/.local/bin/fastc` (where the installer puts it; VS Code started from a desktop menu often has a PATH without it). Explicit compiler paths override discovery. Click Fastc in the status bar to inspect the selected executable. Rebuild the workspace compiler after pulling compiler changes; discovery does not verify binary freshness.

Consolidated syntax: `then` and `do` are highlighted; typed failure keywords `fail` / `fails` are highlighted and have snippets.
Named constructor shorthand `name:` uses the existing punctuation/name grammar;
compiler-backed formatting and diagnostics handle it without an editor parser.
This is not a claim of a complete SC1 migration or a language server.

Byte literals (`'a'`, `'\n'`, `'\x7f'`, ADR 0082, Preview) are highlighted
as character constants with their escapes. The `catchblock` snippet writes a
`catch e { … }` block handler. Jumps written directly in `match` arms
(`2 => continue`) need no grammar change.

Native data and newer syntax (experimental, 0.10.0): `sql { … }` blocks are
highlighted as SQL with `$name` values and `@{…}` splices; `transaction db as
tx`, with `read` and `serializable`, `table` after a record, `predicate`
declarations, `region` statements, `borrow` and `mut` parameters, `test` with
`panics` or `for … in` cases, `assert … fails`, and `view` / `client view`
declarations are keywords only where the compiler reads them as such. Snippets
`sqlone`, `transaction`, `uuidv7` and `options` write a query, a transaction
block, a time-ordered UUID key and command-line options read into a record.
In 0.11.0 the `elapsed` snippet measures how long something took with
std.time's monotonic clock (ADR 0106, experimental). 0.12.0 highlights
strings as the compiler reads them (`{{` and `}}` are literal braces) and
PostgreSQL's transaction forms and limits (ADR 0084). 0.13.0 highlights
`export const` and import aliases (`as`, ADR 0116). 0.14.0 is the first
release attached to Fastc's GitHub releases, and finds a compiler the
installer put in `~/.local/bin` when it isn't on PATH. 0.15.0 comes with
Fastc 0.2.12, whose language server (for other editors; this extension runs
`fastc check` instead) no longer reports a missing `main` in
a project's module files. 0.16.0 comes with Fastc 0.2.13, whose language
server reports a half-typed pattern such as `Shape.` instead of stopping.
0.17.0 comes with Fastc 0.2.14, whose checks name `match` arms written
straight in a `catch` block as such.
See [CHANGELOG.md](CHANGELOG.md).

## Current compiler features (experimental)

The `loginfo`, `importlog`, `typesealed` and `importsecret` snippets cover checked logging and protected types. Run `fastc docs --logs --check-index app.fc` for a static event catalogue and `fastc docs --openapi app.fc` for API schemas. `fastc build app.fc --log warn` removes lower-level log calls after checking them. See `fastc capabilities --json` for stability levels; `supported` means Preview. Numerical (ADR 0064) syntax is planned, not available; the memory features that exist are experimental and listed in `fastc agent`.

### Native server development
The experimental native `fastc lsp` server supports admitted-document diagnostics and prefix-filtered keyword completion using UTF-16 positions. The extension does not yet connect to this server; semantic completion, hover and navigation remain future work. Agents can use `fastc capabilities --json` and `fastc explain resources app.fc --json` separately on saved source.
