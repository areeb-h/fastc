# Fastc for VS Code: changelog

## Unreleased

## 0.19.3 (with Fastc 0.3.4)

- Packaged with Fastc 0.3.4, a security release. The extension itself is
  unchanged.

## 0.19.2 (with Fastc 0.3.3)

- Packaged with Fastc 0.3.3, a security release. The extension itself is
  unchanged.

## 0.19.1 (with Fastc 0.3.2)

- Packaged with Fastc 0.3.2, a security release. The extension itself is
  unchanged.

## 0.19.0 (with Fastc 0.3.1)

- Packaged with Fastc 0.3.1 (`fastc agent cheatsheet`, 26 verified embedded
  recipes including `secure_ledger` and `parallel_stats`, and 14 upgraded
  cross-language compiler diagnostics for faster AI and human iteration).

## 0.18.0 (with Fastc 0.3.0)

- Packaged with Fastc 0.3.0 (exact decimals, property tests, compiler-enforced
  `Secret[T]` zeroization, and security hardening).
- Highlights the `decimal` type and `1.25d` literals (ADR 0086,
  experimental).
- The `testproperty` snippet writes a property test, a test with
  parameters checked on generated arguments (ADR 0101, experimental).

## 0.17.0 (with Fastc 0.2.14)

- Packaged with Fastc 0.2.14, whose checks name `match` arms written
  straight in a `catch e { … }` block as such, with the form to write.
- The README says that the extension runs `fastc check`, not the
  language server its release notes mention.

## 0.16.0 (with Fastc 0.2.13)

- Packaged with Fastc 0.2.13, whose language server reports a pattern
  such as `Shape.` typed without its variant name instead of stopping.

## 0.15.0 (with Fastc 0.2.12)

- The README says italic or "hand-drawn" code comes from the color theme and
  font: the grammar and the two bundled themes set no font styles, checked by
  `test/styles.test.js`.
- Packaged with Fastc 0.2.12, whose language server no longer reports a
  missing `main` in a project's module files.

## 0.14.0 (with Fastc 0.2.11)

- `auto` compiler search also tries `~/.local/bin/fastc`, where
  `scripts/install.sh` puts the compiler, when no `fastc` is on PATH (VS Code
  started from a desktop menu often has a PATH without `~/.local/bin`).
- Releases attach the packaged extension, `fastc-language.vsix`, with its
  `.sha256`; it is built by the release workflow with the vsce 3.9 pinned in
  `packaging/package-lock.json`.
- `test/version.test.js` fails when Cargo.toml's Fastc version has no
  extension release: the newest `## X.Y.Z (with Fastc A.B.C)` section must
  name package.json's version and the current Fastc version.

## 0.13.0 (with Fastc 0.2.10)

- `export const` highlights like `const` (ADR 0116 module constants), and `as`
  in `import a.b as c` and `import a.b.{x as y}` is a keyword.

## 0.12.0 (with Fastc 0.2.8)

- `npx @vscode/vsce package` (the README's build command) works again with
  vsce 3.9: `package.json` names the repository, so the README's link to
  `CHANGELOG.md` resolves, plus the Apache-2.0 license, homepage and issue
  links. The package leaves out the extension's own tests (21.5 KB, was 34 KB).
- Strings highlight as the compiler reads them: `{{` and `}}` are literal
  braces, not the start of an interpolation, so a string such as
  `"fn main() {{ print(\"x\") }}"` no longer colours the rest of the file as
  code and breaks bracket matching. A single `{` opens an interpolation that
  closes at its own `}` (braces nested inside it pair up); `\q` and other
  unknown escapes and a lone `}` are marked as errors; an unclosed string
  stops at the end of its line.
- `transaction snapshot` and `transaction read serializable` are
  highlighted (ADR 0084 Revision 2).
- `transaction` stays highlighted when `lock_timeout 2s` or
  `statement_timeout 30s` follows the handle's name (ADR 0084 PG3c).

## 0.11.0 (with Fastc 0.2.7)

- Snippet `elapsed`: how long something took, with std.time's monotonic
  clock (ADR 0106).

## 0.10.0 (with Fastc 0.2.6)

- `view` and `client view` declarations are highlighted (ADR 0060, 0076).
- Snippets: `sqlone` (a `sql { … }` query with `one`), `transaction` (a
  transaction block), `uuidv7` (a std.uuid key) and `options`
  (std.process command-line options).
- Covers the syntax shipped in Fastc 0.2.4 to 0.2.6, highlighted only where the
  compiler reads it as such: `sql { … }` with `$` values and `@{…}` splices,
  `transaction … as tx` with `read` and `serializable`, `table` records,
  `predicate`, `region`, `borrow`, `test … for (…) in […]` cases and
  `assert … fails`. The `testcases` and `assertfails` snippets came with the
  grammar for these, before this version number moved.

## 0.9.0 (with Fastc 0.2.3)

- Byte literals and the `catchblock` snippet (ADR 0082).

Earlier versions are recorded in the repository's git history.
