# Next batches (after the 2026-12-14 consolidation and 0.2.0)

Status: planned, not started. Source: zero-knowledge agent trials on v0.1.0-preview.1, reported
2026-12-14: a library-catalog web API, the same API served on a port,
and a version on SQLite.
Every item is checked on `main` before work starts: some were fixed
after the preview and only needed the release.

Each batch follows the [language change contract](language-change-contract.md)
and its documentation integrity gate. A change to the Rust lexer's or
parser's output changes its Fastc port in `compiler/` in the same batch
(ADR 0071). New ADRs start at 0081.

## B0. Release follow-up (now)

| # | Item | Done when |
| --- | --- | --- |
| 0.1 | Done 2026-12-14. Regenerate the website's agent resources (`website/agent-resources.sh`) from the v0.2.0 binary, and point the site's download and install text at v0.2.0. | `website/vercel-native/build.sh` passes; `agent-guide.md` names v0.2.0 |
| 0.2 | Done 2026-12-14. README size table from the release's `footprint.json`. | Figures match `footprint.json` |
| 0.3 | Done 2026-12-14. The installer PATH note (done in README and `llms.txt`) on the website's three install copies. | Same sentence on the site |
| 0.4 | Owner: switch Vercel production to `main`; delete the merged branches. | Only `main` on the remote |

## B1. Diagnostics and quick fixes (no language change)

| # | Item | Done when |
| --- | --- | --- |
| 1.1 | `main` with parameters says "milestone 2"; point to `std.process`'s `args()`. | Golden diagnostic names `args()` |
| 1.2 | "invalid or conflicting constructor `Other`" at 1:1: two imported sum types (`NetError`, `SqlError`) share a case name. Point at both imports, name both types, suggest the qualified form (`sqlite.SqlError`). | Golden with two modules |
| 1.3 | Audit every diagnostic that falls back to line 1, column 1. | List in the batch's notes; each has a real span or says why not |
| 1.4 | `std.log` refuses `r.method` of a not-loggable `Request` though the field is a `str`. Decide: checker bug (judge the field's type) or a clearer message. | Golden for the chosen behaviour |
| 1.5 | `fastc check-buffer --help` waits for stdin instead of printing usage. | Prints usage and exits 0 |
| 1.6 | Guide's common mistakes: `X => fail E` needs a block arm; `catch` binds to the call (`(f() catch _).field`); `/` vs `//`. | Checked examples in `fastc agent` |
| 1.7 | Checked guide examples for what the trial used without seeing it: `optional catch fail NotFound(...)`, `.header(...)` on `json(...)`, `str.bytes()`, `flatten()` before `.mount()`. | Each in an example with expected output |

## B2. Output that reaches logs

| # | Item | Done when |
| --- | --- | --- |
| 2.1 | `print` is block-buffered when stdout is a file, so a server's lines never appear. Line-buffer stdout or flush after each `print`, and add printing to stderr and/or `flush()`. | Runtime test with stdout redirected to a file while the program keeps running; benchmark of a print-heavy program before and after |

## B3. Editor and install

| # | Item | Done when |
| --- | --- | --- |
| 3.1 | Module files show a false "entry module has no main function" at 1:1. Check the project's entry and report diagnostics per file, or treat a file with exports and no `main` as a module. | Two-file project: no squiggle on the module, a real error still shown |
| 3.2 | The release workflow builds the `.vsix` and attaches it with its checksum; the extension's `auto` compiler search also tries `~/.local/bin/fastc`; the installer prints the `code --install-extension` line when `code` exists (from WSL it installs into the WSL side). | A clean VS Code install in two commands; extension unit test for the search |
| 3.3 | The extension version follows each release automatically (bumped to 0.8.0 by hand for 0.2.0). | Workflow or check fails on a stale version |
| 3.4 | `fastc fmt` wraps lines past about 100 columns: sum types one case per line (`|`), call arguments, parameters, record fields, maps; never after `=` or before an operator; short guards stay on one line. | Idempotent on every example; golden tests |
| 3.5 | Owner: a Marketplace / Open VSX publisher token as a repository secret, so releases publish the extension and VS Code updates it. | Extension installs from inside VS Code |
| 3.6 | Note in the extension README that italic or "hand-drawn" code comes from the theme and font, not the grammar (no styles are set). | Note present |

## B4. Projects with folders

| # | Item | Done when |
| --- | --- | --- |
| 4.1 | Imports resolve from the entry file's folder, so a module in a subfolder that imports another fails when checked alone. Resolve from the project root (`fastc.toml`). | Golden project with `src/` subfolders, checked from any file |
| 4.2 | `fastc.toml` accepts only `name` and `version`; allow `entry = "src/main.fc"`. | `fastc run` with no file uses it |
| 4.3 | `fastc test main.fc` silently skips other modules' tests. Run imported modules' tests, or say how many were skipped and point to `fastc test`. | Test output names the count |

## B5. Docs for small apps

| # | Item | Done when |
| --- | --- | --- |
| 5.1 | A "small app path" at the top of the guide (HTTP, JSON, SQLite, modules, tests); ownership, regions and layouts marked as skippable for apps. | A trial agent reads the path, not the whole guide |
| 5.2 | Examples read the port from arguments or the environment with a default, instead of hard-coding 8080. | Examples and guide updated |
| 5.3 | Website "agent trials" facts: add trials 2 and 3 (model and time from the owner). | Facts on the site with their dates |

## B6. Language and API (one ADR each, from 0081)

Goal set by the owner: the best developer experience, syntax, safety and
speed. Each ADR compares alternatives, includes rejection cases, editor
grammar, guide, recipes and self-host ports, and measures before and
after where speed is claimed.

| # | Item | Notes |
| --- | --- | --- |
| 6.1 | `std.process.env(name) -> str?` | Today's example calls C `getenv` through `extern` |
| 6.2 | SQL values bound by interpolation: `{x}` inside a SQL literal becomes a bound parameter typed from `x` (`str` to `Text`, `int` to `Int`, `float`, `[byte]` to `Blob`, missing optional to `NULL`) | Never spliced into the text, so ADR 0062's injection rule holds; each call site prepares once. Alternatives: named parameters, a query builder, checking against a schema file |
| 6.3 | Typed rows: `db.query[T](sql)` and `db.query_one[T](sql)` fill records by column name | Errors name the column; no hand decoding of `[[Value]]` |
| 6.4 | `.first()` and `.last()` on arrays, giving `T?` | |
| 6.5 | Long string literals across lines (for SQL) | Must not weaken the rule that an expression doesn't continue onto the next line; self-host lexer |

## Order

B0 first, then B1 and B2 (the trials' sharpest problems), B3, B4, B5,
then B6, whose ADRs can be drafted while B1–B5 land.
