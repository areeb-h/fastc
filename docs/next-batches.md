# Next batches (after the 2026-12-14 consolidation and 0.2.0)

Status (audited 2026-12-23 on v0.2.14): B0 done but the owner's 0.4; B1, B2 and B4 done; B3, B5 and B6 rows marked one by one below. Source: zero-knowledge agent trials on v0.1.0-preview.1, reported
2026-12-14: a library-catalog web API, the same API served on a port,
and a version on SQLite; and a third trial of that SQLite app on v0.2.0,
reported the same day (its release-build crash is 0.5).
Every item is checked on `main` before work starts: some were fixed
after the preview and only needed the release.

**On hold since 2026-12-25 (owner):** new features wait while what exists
is stabilized; [roadmap.md](roadmap.md) lists what continues and what is
held. Defect and assurance rows go on.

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
| 0.4 | Owner: switch Vercel production to `main`; delete the merged branches. As of 2026-12-15 the live site still serves the 0.2.1/0.2.2 pages, because Vercel production isn't deploying from `main`: in the Vercel project settings, set Production Branch to `main` and redeploy, before deleting `website/landing`. The cloud sessions can't delete remote branches (the git proxy refuses); the merged branches are listed for the owner to delete. | The live site shows the current release; only `main` and active work branches on the remote |
| 0.5 | Done 2026-12-14: v0.2.1 published (fd9b770, run 49285459961), docs and site pinned (4f25061). GCC release builds corrupted an error passed up with `?` (a `std.http` server crashed on its first 422). Generated structs now declare their padding (ADR 0080 amendment). | v0.2.1 published; README, `llms.txt`, installer example and site pinned to it, with its `footprint.json` figures |
| 0.5b | Done 2026-12-14: v0.2.2 published (6d7ebf2, run 49351494428): the empty form number crash, `break` inside a `match` leaving only the `match`, output written by destination (ADR 0081; Hello World 22,568 bytes, was 17,520). Site has a versions page. | v0.2.2 published; README, `llms.txt`, installer example, agent resources and site pinned to it, with its `footprint.json` figures |
| 0.5c | Done 2026-12-14: v0.2.3 published (72a068c, run 49371597293): no other process can take a server's port (std.net set `SO_REUSEPORT`; `serve_workers` now binds its own steered group), HTTP/1.0 keep-alive confirmed, ADR 0082 (byte literals, `catch e { … }` blocks, jumps in `match` arms). Found after release: a `musl-gcc -static` build of a std.net program failed (`linux/filter.h`), fixed at 29ab317, released in v0.2.4. Web server sizes on the site measured anew: 127,136 bytes stripped (glibc), 163,360 static. VS Code extension 0.9.0. | v0.2.3 published; README, `llms.txt`, installer example, agent resources and site pinned to it, with its `footprint.json` figures; examples pass against the release binary |
| 0.5d | Done 2026-12-14: v0.2.4 published (a9aad5e, run 49383784447): generic calls given nothing for a type parameter (a `transaction` whose body returns nothing) compile, std.net builds with `musl-gcc -static` again, a `Secret` given where its value is wanted names `.reveal()`, and the agent tooling (start topic, recipes `route_tests`, `cli_options`, `library_api`, `docs --source`). Web server sizes measured with the release: 127,136 bytes stripped (glibc), 163,360 static, serving. | v0.2.4 published; README, `llms.txt`, installer example, agent resources and site pinned to it, with its `footprint.json` figures |
| 0.5e | Done 2026-12-15: v0.2.5 published (ac2c2b5, run 49538152855): ADR 0083 native data (`sql { … }` blocks, typed rows checked fully, `[database.NAME]` migrations checked when compiling, predicates, `transaction` blocks, `table` records), 15 items Preview (ADR 0070), `fastc test --verbose`, `min`/`max` and `x in xs`, `serve_workers` no longer slower with more workers. Download 3.55 MB and installed 8.47 MB (were 2.84 and 6.96): the compiler links SQLite for the schema check, plus the native data checker (`docs/native-data/db0-size.md`). Web server sizes measured with the release: 127,136 bytes stripped (glibc), 163,360 static, serving. | v0.2.5 published; README, `llms.txt`, installer example, agent resources and site pinned to it, with its `footprint.json` figures |
| 0.5f | Done 2026-12-15: v0.2.6 published (0b9f8c3, run 49600456151; 3.69 MB download, 8.88 MB installed, web server 127,200 bytes stripped and 163,424 static, serving), std.uuid with every RFC 9562 version, literals checked when compiling, SQLite and PostgreSQL columns and benchmarks (ADR 0100 U1–U5); std.postgres over verified TLS and SCRAM (ADR 0084 PG1); std.sql's engine-neutral types (imports of `SqlError` move there); `std.process.options()` (ADR 0099); test cases and `assert … fails` (ADR 0093 T2, T3); tuple assignment (ADR 0102); `run --fast` / `build --fast` (ADR 0103); maps' smaller header (ADR 0098); operands evaluated left to right when one can panic. The versions page now has 0.2.4, 0.2.5 and 0.2.6 sections whose examples compile on this release (the 0.2.4 and 0.2.5 ones import `SqlError` from std.sql); VS Code extension 0.10.0. Footprint figures and the run number to be filled from the release's `footprint.json`. | v0.2.6 published; README, `llms.txt`, installer example, agent resources (`website/agent-resources.sh --check` against the published binary), editor and site pinned to it, with its `footprint.json` figures |
| 0.5g | Done 2026-12-15: v0.2.7 published (dd91a98, run 49647039966; 3.68 MB download, 8.81 MB installed, web server 127,200 bytes stripped and 163,424 static, serving), std.time (ADR 0106); large release builds optimized at link time over every core (ADR 0104, NB-B); stores in range loops without bounds checks (NB-D); fixes from application use: subfolder files checked alone resolve imports from the project root, `fastc check` of a library without `main`, route tables and OpenAPI through `same_origin`, `cors`, `mount`, `through` and wrapping functions, `cors` and `cookie` as functions, empty `[]` in test cases, the renamed `SqlError` variant; self-hosting SH4b steps 4–6; ADR 0105 proposed; NB0 slices 3 and 4. | Release published, docs and site pinned to its footprint |
| 0.5h | Done 2026-12-16: v0.2.8 published (0f24af7, run 49707175975; 3.82 MB download, 9.24 MB installed, web server 131,360 bytes stripped and 167,584 static, serving), PostgreSQL transactions, row locks and limits (ADR 0084 PG3a–c); C1, resumable frames (ADR 0107); array `first`, `last` and `flatten` (ADR 0108); `[package] entry`, `std.process.env`; std.http, std.fs and package hardening; fixes: RI1 float comparisons, the block check's loop and guard flow, `fastc check` with a broken manifest, the golden suite in the shipped configuration; self-hosting SH4c steps 1–5 and SH4d's first; NB0 slices 5–8. | Release published, docs and site pinned to its footprint |
| 0.5i | Done 2026-12-16: v0.2.9 published (b4fd124, run 49816426689; 3.83 MB download, 9.27 MB installed, web server 131,360 bytes stripped and 167,584 static, serving), in-place `xs.sort()` and `xs.sort(a..b)` (ADR 0110 A1), grouped module imports (ADR 0111), `--help` and `usage[T]` for `std.process.options()`, std.sqlite confined to its own database, pinned and attested releases with a security workflow, and the C1 cancellation leak of a looped-over `std.memory` block fixed. |
| 0.5j | Done 2026-12-19: v0.2.10 published (fb1f774, run 50445700306; 3.98 MB download, 9.67 MB installed, web server 135,592 bytes stripped and 175,904 static, serving), module constants, import aliases and typed lambda parameters (ADR 0116), `std.math` and wrapping arithmetic (ADR 0115), bounded HTTP request tasks that park sleeping handlers (ADR 0107 C2), Preview batches 3 and 4 (ADR 0070, ADR 0113), faster calls through large function types (ADR 0008), AArch64 CI, an uncaught error reported by its type unless `Show` and `Log`, and bounded route clash checking. Gate 25/25 on fb1f774; footprint pinned in README, site, installer, llms.txt and agent resources. |
| 0.5k | Done 2026-12-19: v0.2.11 published (3d625e9, run 50533565265; 4.07 MB download, 9.90 MB installed, web server 135,592 bytes stripped and 175,904 static, serving; VS Code extension 0.14.0 attached as `fastc-language.vsix` with its digest), batch 5 of Preview: generics, interfaces and function values (ADR 0119), exact-width constants (ADR 0116, amended), numeric loops without bounds and overflow checks after one test, sums in checked blocks and `restrict` after an overlap test (ADR 0118, security-reviewed; its three findings fixed before release), `fastc symbols` for generic functions, release ASan goldens in CI, std.par proposed (ADR 0117), and a function value reading a `mut` parameter holds its copy. Gate 25/25 on 3d625e9; footprint pinned in README, site, installer, llms.txt and agent resources. |
| 0.5l | Done 2026-12-20: v0.2.12 published (acd215c, run 50567619713; 4.26 MB download, 10.39 MB installed, web server 139,696 bytes stripped and 180,032 static, serving; VS Code extension 0.15.0 attached as `fastc-language.vsix` with its digest), batch 6: std.par P0/P1 parallel loops with the sequential answer (ADR 0117, security-reviewed; its findings fixed before release), operators for user types, Unicode case mapping with `ascii_upper`/`ascii_lower` (ADR 0122), loop nests, masks and element counters (ADR 0124, security-reviewed; both findings fixed before release), interface conformance for types named in bodies, and the batch-6 runtime and tooling items. Gate 25/25 on acd215c; footprint pinned in README, site, installer, llms.txt and agent resources. |
| 0.5m | Done 2026-12-22: v0.2.13 published (0722841, run 50964605269; 4.38 MB download, 10.66 MB installed, web server 156,272 bytes stripped and 188,416 static, serving; VS Code extension 0.16.0 attached), a security release: twelve fixes from an agent red-team audit (std.memory blocks in calls and lambdas, slice loops, std.par arity, std.http buffer budget and response checks, packed printing, type and value size limits, `uuid.parse_urn`), each on its own branch with its own review and full gate, plus the evaluation-order, formatting and build fixes listed in the changelog. Gate 25/25 on 0722841; footprint pinned in README, site, installer, llms.txt and agent resources. |
| 0.5n | Done 2026-12-23: v0.2.14 published (f91e41d, run 51419905410; 4.40 MB download, 10.72 MB installed, web server 156,272 bytes stripped and 188,416 static, serving; VS Code extension 0.17.0 attached): the security and other fixes listed in the changelog, each on its own branch with its own full gate, and a description for every std export. Gate 25/25 on f91e41d; footprint pinned in README, site, installer, llms.txt and agent resources. |
| 0.5o | Done 2026-12-25: v0.3.0 published (20d0d64, run 51866543880; 4.63 MB download, 11.35 MB installed, web server 205,512 bytes stripped; VS Code extension 0.18.0 attached): exact fixed-point `decimal[P, S]` (ADR 0086), property-based tests (ADR 0101), compiler- and runtime-enforced `Secret[T]` zeroization, and consolidated security hardening across HTTP, `std.auth`, PostgreSQL, manifests, and byte-order helpers. |
| 0.5p | Done 2026-12-26: v0.3.1 published (6ef089d, run 51868520384; 4.63 MB download, 11.37 MB installed, web server 205,512 bytes stripped, todo_server 304,264 bytes stripped; VS Code extension 0.19.0 attached): `fastc agent cheatsheet` (~4.4 KB one-page AI card), 14 upgraded cross-language compiler diagnostics, two new embedded tested recipes (`secure_ledger` and `parallel_stats`, 26 total), reorganized docs navigation, no-GC comparison on website/README, and WSL 2 + VS Code install guides. Footprint pinned in README, site, installer, llms.txt, agent resources and docs. |
| 0.5q | Done 2026-12-30: v0.3.2 published (6d95525, run 52706402574; 4.65 MB download, 11.40 MB installed; VS Code extension 0.19.1 attached): the security fixes listed in the changelog. The first release from a tag only an administrator can make, after every required check and the full gate passed on the commit. |
| 0.5r | Done 2026-12-30: v0.3.3 published (`8f3b537e`; VS Code extension 0.19.2 attached): the security fixes listed in the changelog, reviewed by an AI agent that didn't write them. Install commands, agent resources and docs pinned to it; size and speed tables stay as measured with 0.3.1. |
| 0.5s | Done 2027-01-02: v0.3.4 published (`3eef9ce2`; VS Code extension 0.19.3 attached): the std.http security fixes listed in the changelog, reviewed by an AI agent that didn't write them. Install commands, agent resources, docs and the build image pinned to it; size and speed tables stay as measured with 0.3.1 and 0.3.3. |
| 0.6 | Done 2026-12-19: `golden_release_asan` in `crates/cli/tests/golden.rs` (ignored by default) builds every golden program as `fastc run` does, its C and the runtime compiled by `gcc -fsanitize=address -fno-omit-frame-pointer` with a cache of its own, and checks its stdout, exit code and stderr against the same expectations (leaks stay the debug build's check); the security workflow's `release-asan` job runs it on every pull request and on `main`. Locally: 209 runnable programs passed in 127 s on 4 vCPUs (GCC 13.3.0), each binary linking libasan. The guide's Workflow says to run `fastc test --release` before shipping (it existed: ADR 0052). Was: the test runner builds in debug mode, and only one program (`union_padding`) is built in release mode under GCC with AddressSanitizer. Run every golden program that way in CI, and say in the guide that `fastc test --release` exists. | CI stage; guide line |

## B1. Diagnostics and quick fixes (no language change)

| # | Item | Done when |
| --- | --- | --- |
| 1.1 | Done 2026-12-14 (816d661c): the error names `process.args()`; golden `err_main_params`. Was: `main` with parameters says "milestone 2"; point to `std.process`'s `args()`. | Golden diagnostic names `args()` |
| 1.2 | Done 2026-12-14 (816d661c): the clash is reported at the `import`, names both types and suggests importing one as a module (`fs.FsError`); golden `err_ctor_clash`. Was: "invalid or conflicting constructor `Other`" at 1:1: two imported sum types (`NetError`, `SqlError`) share a case name. Point at both imports, name both types, suggest the qualified form (`sqlite.SqlError`). | Golden with two modules |
| 1.3 | Done 2026-12-14: list in the B1 notes below; the editor's fallbacks were B3.1. Was: Audit every diagnostic that falls back to line 1, column 1. | List in the batch's notes; each has a real span or says why not |
| 1.4 | Done 2026-12-14 (cfd03ddf): by design (ADR 0063); the help shows the program's own `method = r.method` step; golden `err_log_request`. Was: `std.log` refuses `r.method` of a not-loggable `Request` though the field is a `str`. Decide: checker bug (judge the field's type) or a clearer message. | Golden for the chosen behaviour |
| 1.5 | Done 2026-12-14 (cfd03ddf): every command answers `--help`/`-h` without reading stdin; unit test in `crates/cli/src/main.rs` over every listed command. Was: `fastc check-buffer --help` waits for stdin instead of printing usage. | Prints usage and exits 0 |
| 1.6 | Done 2026-12-14 (cfd03ddf): `fastc agent topic mistakes`, one checked program; `guide_programs_check_and_print_what_they_say` in `crates/cli/tests/embedded_examples.rs`. Was: Guide's common mistakes: `X => fail E` needs a block arm; `catch` binds to the call (`(f() catch _).field`); `/` vs `//`. | Checked examples in `fastc agent` |
| 1.7 | Done 2026-12-14 (cfd03ddf): each form in the same `mistakes` program, run with stated output by the same test. Was: Checked guide examples for what the trial used without seeing it: `optional catch fail NotFound(...)`, `.header(...)` on `json(...)`, `str.bytes()`, `flatten()` before `.mount()`. | Each in an example with expected output |
| 1.8 | Done 2026-12-14 (cfd03ddf): arms ending in `break` or `continue` count as leaving; goldens `catch_match_leaves` and `err_catch_match_falls`, confirmed on v0.2.11 (2026-12-19). Was: `catch e => match e { … }` whose arms all end in `continue` is refused ("this `match` gives no value") although the help suggests leaving with `continue`. Accept a `match` whose arms all leave, or reword the help. | Golden for the chosen behaviour |

### B1 notes

All eight items are done, each with a golden; the `.err` goldens added end
in `(no other errors)`, which makes the golden test refuse any further
error, so a cascade can't return unnoticed.

- 1.1: `err_main_params`. 1.2: `err_ctor_clash` (std.sqlite's `Busy` and a
  program's), plus spans and messages for the other type and case name
  checks of programs with imports.
- 1.3, every diagnostic that can fall back to line 1, column 1:
  - "this program has no `fn main()`": nothing to point at; reported at the
    start of the entry file on purpose.
  - Module checker "empty module graph", "module index overflow", "invalid
    function scope", "invalid type scope", "invalid exported definition
    identity", and the resolver's "invalid import graph": internal
    invariants a loaded graph always meets, not reachable from source.
  - `type_span` (1.2's clash location): the name in the `import`, else the
    import of the type's module; a type reaches a module only through one.
  - An import cycle with no import found between two of its modules: not
    reachable, a cycle is found through imports.
  - std's "isn't marked `builtin`": a compiler-and-std mismatch, caught by
    the test suite, never by user source.
  - The editor's "Workspace analysis incomplete" at 1:1 and the false "no
    main" on module files are B3.1 (the false "no main" done 2026-12-19).
- 1.4: by design (ADR 0063: taking a part out of a value that isn't `Log` is
  a named step). The help now shows that step with the program's own path
  (`method = r.method`, then `{method}`). Golden `err_log_request`.
- 1.5: every command answers `--help` and `-h` from the usage list without
  reading stdin, files or the cache; a unit test covers every listed
  command.
- 1.6/1.7: the guide's "Common mistakes" section (`fastc agent topic
  mistakes`), one program covering every form, with the message each wrong
  form gets. Three diagnostics improved on the way: the `catch` fallback's
  field (`err_catch_field`), `.flatten()` before `.mount()`
  (`err_routes_unflattened`, which also removed two follow-on errors from
  generic inference), and a `match` arm that doesn't parse
  (`err_match_arm_jump`, same recovery in the self-hosted parser). A test
  checks every guide program and runs each one with stated output.
- 1.8: arms ending in `break` or `continue` count as leaving.
  `catch_match_leaves` (accepted) and `err_catch_match_falls` (still
  refused).

## B2. Output that reaches logs

| # | Item | Done when |
| --- | --- | --- |
| 2.1 | Done 2026-12-14 (cf304e44, ADR 0081 as amended): destination-aware output; `crates/cli/tests/print_output.rs`, `bench/output`. Was: `print` is block-buffered when stdout is a file, so a server's lines never appear. Line-buffer stdout or flush after each `print`, and add printing to stderr and/or `flush()`. | Runtime test with stdout redirected to a file while the program keeps running; benchmark of a print-heavy program before and after |
| 2.2 | Done 2026-12-14 (cf304e44, released in v0.2.2): typed error naming the field; golden `form_empty_fields`. Was: (Trial on v0.2.1.) `qty=` (an empty form value for a number) panics in `json.decode_form`, so `r.form()` ends a std.http server (exit 101). | Typed error at every field type, fuzzed; golden through `handle` |

Done. 2.1 per ADR 0081 as amended: line buffering (the first fix, 6 to
13 times slower for bulk output) was replaced before release by
destination-aware output. A terminal gets each line when printed. A file
or pipe gets whole lines before every wait (every `extern` call), at
`eprint`, std.log, panic and exit, and within 10 ms of running time,
in writes of at most `PIPE_BUF` to a pipe. 2,000,000 lines: file
0.122 s to 0.045 s, pipe 0.184 s to 0.068 s (30 runs, `bench/output`),
no allocation per line, no torn lines among programs sharing a pipe.
`eprint` writes stderr at once; no `flush()`. `print_output.rs` reads
the lines while the program is blocked on stdin, and through a pipe
while it computes. 2.2: `number` in std/json.fc read a byte before checking one
was there; it now takes any text. Each form field type was fed empty,
sign-only, spaced, hex, NaN, overlong and non-ASCII values: no panic, each
a typed error naming the field (`form_empty_fields` golden, which exits
101 on the old decoder). Fixed in v0.2.2 (published 2026-12-14): any client could stop
a v0.2.0 or v0.2.1 server that reads a form with a number field.

## B3. Editor and install

| # | Item | Done when |
| --- | --- | --- |
| 3.1 | Done 2026-12-19: `fastc check`/`check-buffer` ask for `main` only of a file that declares it, a project's `main.fc` or a file exporting nothing (7ecf607b, v0.2.7); the language server checks each open file in its module graph and never asks for `main`. Tested by `language_server_reports_module_files_without_a_false_main_error` (two-file project over `fastc lsp`: no diagnostic on the module, a real error reported on the module at its span, none on the entry) and `check_of_a_library_file_needs_no_main` in `crates/cli/tests/editor_buffer.rs`. Left: the server's "Workspace analysis incomplete" fallback when a graph can't be loaded at all is still at 1:1. Was: Module files show a false "entry module has no main function" at 1:1. Check the project's entry and report diagnostics per file, or treat a file with exports and no `main` as a module. | Two-file project: no squiggle on the module, a real error still shown |
| 3.2 | Done 2026-12-19, not yet exercised by a release: `distribution.yml`'s `vscode` job runs the extension's tests and packages `fastc-language.vsix` with vsce 3.9.2 from `editors/vscode/packaging/package-lock.json` (`npm ci --ignore-scripts`, Node 22.23.5, `actions/setup-node` pinned by SHA); `publish` checks its `.sha256`, attests it with the archive and attaches both. `auto` tries `~/.local/bin/fastc` when no `fastc` is on PATH (`test/compiler.test.js`). With `code` on PATH the installer prints the download-check-install commands (and the WSL note) and installs nothing. Was: the release workflow builds the `.vsix` and attaches it with its checksum; the extension's `auto` compiler search also tries `~/.local/bin/fastc`; the installer prints the `code --install-extension` line when `code` exists (from WSL it installs into the WSL side). | A clean VS Code install in two commands; extension unit test for the search |
| 3.3 | Done 2026-12-19: `editors/vscode/test/version.test.js` (gate's editor stage and the release workflow before packaging) fails unless CHANGELOG.md's newest `## X.Y.Z (with Fastc A.B.C)` names package.json's version and Cargo.toml's workspace version, and the README installs `fastc-language-X.Y.Z.vsix`. The bump stays by hand, checked. Was: the extension version follows each release automatically (bumped to 0.8.0 by hand for 0.2.0). | Workflow or check fails on a stale version |
| 3.4 | Done 2026-12-19: `fastc fmt` wraps a line whose code passes 100 characters, one place a pass until nothing changes: a sum type's cases one a line (`|`), a method chain one call a line (`.`), the outermost call argument, parameter, record field, tuple or list group one element a line; never after `=` or before an operator, so guards and conditions stay on one line. Maps aren't wrapped (a line end inside braces ends a statement). Idempotent on all 785 repository sources; `crates/syntax/tests/fmt_constructs.rs` B3.4 tests; self-hosted formatter identical (`tests/self-host/fmt/wrapping.fc`, `scripts/self-host-fmt.sh`); the gate's formatting set and `examples/recipes` reformatted, goldens and embedded recipes pass. | Idempotent on every example; golden tests |
| 3.5 | Open (2026-12-19, owner): a Marketplace / Open VSX publisher token as a repository secret, so releases publish the extension and VS Code updates it. | Extension installs from inside VS Code |
| 3.6 | Done 2026-12-19: `editors/vscode/README.md` says it, with the `editor.tokenColorCustomizations` override; `editors/vscode/test/styles.test.js` checks the note and that the grammar and both bundled themes set no `fontStyle`. Was: Note in the extension README that italic or "hand-drawn" code comes from the theme and font, not the grammar (no styles are set). | Note present |

## B4. Projects with folders

| # | Item | Done when |
| --- | --- | --- |
| 4.1 | Done: a file checked alone resolves imports from its project's root, the nearest folder with `fastc.toml` (CLI, `check-buffer` and the language server); databases and `[log]` come from the same project. | `crates/cli/tests/editor_buffer.rs` checks a project's subfolder files from the root and from the subfolder |
| 4.2 | Done 2026-12-15 (ADR 0051, amended): `[package] entry = "src/main.fc"`, a `.fc` file inside the project, is what `run`, `build` and `check` use given no file. Was: `fastc.toml` accepts only `name` and `version`; allow `entry = "src/main.fc"`. | `fastc run` with no file uses it |
| 4.3 | Done 2026-12-15 (ADR 0052, amended): a file named is tested with the project modules it imports, as §3 said; the count line counts their files and tests. Was: `fastc test main.fc` silently skips other modules' tests. Run imported modules' tests, or say how many were skipped and point to `fastc test`. | Test output names the count |

## B5. Docs for small apps

| # | Item | Done when |
| --- | --- | --- |
| 5.1 | Done 2026-12-19: the guide's first section (`fastc agent topic start`) opens with the small app path: recipe `library_api`, then the `syntax`, `tests`, `mistakes`, `logging` and `boundaries` topics, modules, std docs and `fastc symbols . --json`, and what apps can skip (`borrow`/`mut` parameters, `region`, `std.memory`, layouts, `explain resources`, `extern`). Checked by `the_small_app_path_opens_the_guide_and_names_what_exists` (`crates/cli/src/info_cli.rs`): every topic, recipe and std module it names exists. Whether a trial agent reads only the path needs the next trial. Was: A "small app path" at the top of the guide (HTTP, JSON, SQLite, modules, tests); ownership, regions and layouts marked as skippable for apps. | A trial agent reads the path, not the whole guide |
| 5.2 | Done 2026-12-15. `library_api` and `cli_options` read `--port` with `process.options()` (default 8080); `todo_server` reads `--port`, else `PORT`, else 8080, and refuses a port that isn't a number instead of falling back to 8080; the guide's `serve` examples take `o.port`. | Examples and guide updated |
| 5.3 | Open (2026-12-19, owner): website "agent trials" facts: add trials 2 and 3 (model and time from the owner). | Facts on the site with their dates |

## B6. Language and API (one ADR each, from 0081)

Goal set by the owner: the best developer experience, syntax, safety and
speed. Each ADR compares alternatives, includes rejection cases, editor
grammar, guide, recipes and self-host ports, and measures before and
after where speed is claimed.

| # | Item | Notes |
| --- | --- | --- |
| 6.1 | Done 2026-12-15. `std.process.env(name) -> str? fails EnvError` and `env_secret(name)` (ADR 0074, amended); `todo_server` and the benchmarks no longer declare `getenv` | Today's example calls C `getenv` through `extern` |
| 6.2 | Replaced by [ADR 0083](adr/0083-native-data.md) (accepted; DB1 implemented, experimental): `sql { … }` blocks with `$x` bound parameters, not `{x}` holes in string literals | `{x}` splices text everywhere else in Fastc; binding needs its own syntax |
| 6.3 | Replaced by [ADR 0083](adr/0083-native-data.md): rows decoded into records by column name (DB1, experimental: `one`, `maybe`, `all`), checked against the migrations when compiling (DB3, experimental: `[database.NAME]`, `fastc explain sql`, `require_schema`) | Errors name the column; no hand decoding of `[[Value]]` |
| 6.4 | Done 2026-12-15 (ADR 0108): `.first()` and `.last()` on arrays, giving `T?` (refused on `[T?]`); `flatten()` on `[[T]]`, route tables keeping std.http's | The v0.2.0 trial looked for both |
| 6.6 | Done 2026-12-19 (ADR 0116 amendment, experimental): `shapes.Circle(r)`, `f.Missing(name:)`, `net.Denied` / `fs.Denied(path:)` in one error set; Rust parser, self-hosted parser (`tests/self-host/parser/qualified_patterns.frag`), checker, guide; goldens `patterns_qualified`, `err_patterns_qualified`. ADR 0116 had already made bare names match an imported module's variants. Was: Qualified patterns: `sql.Engine(code, message)` in `match` | Today only the construction is qualified, so a case clash (B1.2) can't be matched by module |
| 6.7 | Done 2026-12-19 ([ADR 0122](adr/0122-unicode-case-mapping.md)): `upper()` and `lower()` follow Unicode 15.1's full case conversion with Final_Sigma and no locale (`"straße émile".upper()` is `STRASSE ÉMILE`), 6.2 KB of generated tables, ASCII in one vectorized loop; `ascii_lower()` and `ascii_upper()` (experimental) keep ASCII mapping, and std.http uses them, so its behaviour is unchanged. Was: `STRAßE éMILE` (ASCII only) | `scripts/check-case-mapping.py` (7,072,391 conversions equal to Python 3.13's), golden `unicode_case`, self-hosted checker comparison |
| 6.8 | Done 2026-12-19: release and `--fast` builds print `panic: stack overflow` and exit 101 after the pending stdout lines (runtime/src/stack.c: an alternate signal stack and a SIGSEGV/SIGBUS handler that compares the fault address with the faulting stack pointer, `write(2)` only); other faults print a line and keep their default action; forked std.http workers inherit it; `fastc test` names the overflow in debug (AddressSanitizer) and release. Was: 10 million nested calls end in a bare SIGSEGV | `crates/cli/tests/stack_overflow.rs`, runtime `test_stack_guard` (overflow, wild pointer, kill); startup about 0.3 µs (3 system calls), Hello World +272 bytes unstripped, same stripped size |
| 6.9 | Done 2026-12-19 (experimental): `fastc symbols DIR --json` or `fastc symbols fastc.toml --json` lists every module's own declarations under `modules` (`module`, `file`, `revision`, then the v1 members), errors once each; a module file alone gives its own (it was refused). docs/formats.md; `symbols_over_a_project_lists_every_module` in `crates/cli/tests/editor_buffer.rs`. | Was: today it takes one file |
| 6.10 | Done 2026-12-16: `std.process.options()` (ADR 0099) reads `--port 9000` and `--port=9000`, typed values with defaults, refuses unknown options naming them, and answers `--help` with usage text made from the record (`usage[T]`, ADR 0099 amendment) | A trial wrote its own parser: `json.decode_form` over `args()` ignores unknown names and needs its own pairing loop |
| 6.11 | Done 2026-12-19 (ADR 0062 amendment): a check may give std.json's `Refusal(field:, message:)`; the `JsonError` names that field, at the value sent for it; golden `json_check_field` (form through `handle`, JSON, `decode_form`, a `str` check beside it), `err_sealed` help. Was: A `json(check:)` refusal names no field (`field: ""`), so a form error can't say which input was wrong | The check names the field it refuses, or field-level checks |
| 6.12 | Slice P1 done 2026-12-19 ([ADR 0121](adr/0121-http-handler-panics.md)): a panic, or a release build's stack overflow, while a request is handled answers it 500 (`connection: close`; nothing when an earlier answer is still unsent) before the process ends; the panic is logged as before and `serve(routes: …)`/`serve_workers` restart the worker at once. Planned: P2 supervising a one-process `serve(l, handler)`, P3 recovering in the process once a request's memory and handles can be abandoned soundly. Was: a panic in one request handler ends the whole std.http server | `std_http` `a_panicking_request_is_answered_500_before_the_process_ends`, `std_http_tasks` `a_handler_panicking_after_a_sleep_is_answered_500`, `std_http_workers` panics test |
| 6.13 | Done 2026-12-14 by ADR 0082: the help after "a `catch` handler is one expression" suggested `catch e => return report(e)`, refused in a function returning nothing. `catch e => { … }` now says "a `catch` handler after `=>` is one expression, not a block" and points to `catch e { … }` | The suggestion checks where it is given |
| 6.14 | Done 2026-12-14, released in v0.2.3: ADR 0082 byte literals, `catch e { … }` blocks and jumps in `match` arms (experimental), std.json and the self-hosted lexer and parser rewritten with them; fixed `_ if x == n => …` failing to parse | Self-host comparisons identical; goldens; no emitted-C or timing change |
| 6.15 | Proposed 2026-12-20, consolidated after five outside reviews and refined after a sixth ([ADR 0125](adr/0125-std-xml.md)), not implemented: `std.xml` with typed `decode`/`encode` mapped by an `xml(...)` clause or block beside `json`, typed queries (`doc.one/maybe/all[T]("path")`) and element views instead of a node tree, streaming `xml.import_file` (reads the whole document) and `xml.read_file` (may stop early), namespaces always on, every DOCTYPE refused, separate parse, stream and query limits | Owner approval of the ADR; then slices X1–X4, X1 security-reviewed and fuzzed |
| 6.16 | Proposed 2026-12-20 ([ADR 0126](adr/0126-format-blocks.md)): `json { … }` and `xml { … }` format blocks, one line per field, meaning exactly what the clause means | F1 with the byte-for-byte equivalence test and refusal goldens |
| 6.17 | Proposed 2026-12-20 ([ADR 0127](adr/0127-type-aliases.md)): `alias Amount = decimal[18, 2]`, a second name for a type, never a new type | A1 with refusal goldens and tool output showing both names |
| 6.5 | Open (2026-12-19): not started; B3.4's formatter leaves long strings on one line. Long string literals across lines. For SQL, [ADR 0083](adr/0083-native-data.md)'s `sql { … }` blocks span lines; other long text keeps raw strings | Must not weaken the rule that an expression doesn't continue onto the next line; self-host lexer |

## B7. A better `fastc.toml` (owner decision 2026-12-19)

The manifest stays TOML (ADR 0051's subset, parsed by fastc itself, no
dependency); a manifest written in Fastc syntax was considered and set
aside, since TOML keeps outside tooling and familiarity and the tooling
below gives typed errors, completion and validation. Planned for the
batch after batch 6; nothing here is implemented yet.

| # | Item | Done when |
| --- | --- | --- |
| 7.1 | Typed manifest checks with compiler-quality errors: the parser keeps every key's and value's position; unknown keys get "did you mean" and the table's keys; values name what is allowed (`engine` must be "sqlite" or "postgres"); duplicate databases, a `git` dependency without `rev`, a `rev` that isn't a commit, a `path` outside the project and a missing `entry` are refused | Each refusal has a test with its span and help text |
| 7.2 | `fastc check` reports manifest diagnostics in the same `--json-v1` format as code, and the language server shows them in `fastc.toml` | `editor_buffer.rs` and extension tests show a squiggle on a bad key |
| 7.3 | A JSON Schema for `fastc.toml` (`fastc.schema.json`), published with each release and on the site, so Taplo / Even Better TOML give completion, hover docs and validation; `fastc init` writes the `#:schema` line | The schema accepts every example project and refuses the 7.1 cases; a test keeps it in step with the parser |
| 7.4 | The accepted TOML subset documented in `docs/formats.md`; anything outside it (dates, floats, multi-line strings, dotted keys) is refused with an error saying so, never misread | A test per refused construct |
| 7.5 | `fastc explain project [--json]`: the entry, each dependency with its pinned commit, the databases and the log defaults the manifest resolves to | Golden output for an example project, text and JSON |
| 7.6 | `fastc add`, `update` and `init` keep comments, order and spacing and write keys in a canonical order; `fastc fmt fastc.toml` normalizes a manifest | Round-trip tests on commented manifests |
| 7.7 | `fastc check` reports a dependency in the manifest but not the lockfile, and the reverse | Tests for both directions |
| 7.8 | A version in the schema (the release's), so future manifest changes give migration messages instead of unknown-key errors | A test with a future key naming the release that adds it |

## B8. Numeric code, from a downstream trial of 0.2.12 (2026-12-20)

A quantum-simulation library moved to 0.2.12: std.par made noisy
10-qubit gates 3–4× faster and operators replaced `add(mul(a, b), …)`;
eigenvectors went from 729 to 647 ms (C 590, Rust 574). Its findings for
the language, besides the loop-nest build failure fixed separately
(8.4–8.6 come from a second project's std.par report):

| # | Item | Done when |
| --- | --- | --- |
| 8.1 | More threads can be slower: a 20-qubit gate pass takes 72 ms on 3 threads and 110 ms on the default 6 (probably memory bandwidth, unconfirmed). Measure it, then decide between a per-call thread limit (`par.map(xs, f, threads: 3)`), a smaller default for memory-bound calls, and std.par P2's in-place forms, which avoid the copy | Part done on main (unreleased): a per-call `threads:` argument (ADR 0117 amendment 2026-12-21). Still to do: a benchmark of the case and the cause measured |
| 8.2 | Generic number types: operator functions can't be generic, and interfaces have no `Self`, so generic code can't make a constant such as `4.0` in its own type | An ADR choosing between `Self` in interfaces, generic operator functions and conversion functions (`T.from_float(4.0)`), with rejection cases |
| 8.3 | std.par workers can't read nested arrays (`[[float]]`), which keeps an eigensolver on one core | Nested arrays of plain values readable in workers (ADR 0117 P2 or later), with the race and leak tests of P0/P1 |
| 8.4 | A `serve_workers` server that reads its pages with std.par before serving was refused (the pool had started threads before the fork) | Done on main (ac16d2b9, unreleased): a `serve_workers` child starts its own pool, and the refusal stays only for threads started in the parent |
| 8.5 | The sequential cutoff counts elements, not work: fewer than 8,192 elements always ran on one thread, so 2,000 expensive items never went parallel. Only `reduce` and `map_reduce` took `chunk:` | Done on main (unreleased): `chunk:` on `map`, `map_indexed` and `tabulate`, and with `chunk:` the cutoff is two pieces (ADR 0117 amendment 2026-12-21); per-item weights left out unless a benchmark shows `chunk:` isn't enough |
| 8.6 | `FASTC_THREADS` defaults to every CPU the process may use, and could only be set from outside the program | Part done on main (unreleased): a per-call `threads:` argument. A `[par] threads` default in `fastc.toml` waits for a case `threads:` and `FASTC_THREADS` don't cover (it changes the driver's C invocation, a security-review path) |

## B9. Banking (owner decision 2026-12-20)

What a bank, payment or accounting system needs from the language and
std, in this order. Items 9.1, 9.3, 9.5 and 9.9 are language work; the rest
are std or packages that build on it.

| # | Item | Done when |
| --- | --- | --- |
| 9.1 | Exact decimals, `decimal[P, S]`, as already decided in [ADR 0086](adr/0086-decimal.md) (accepted in direction 2026-12-14), plus its proposed Revision 2: exact `split` and `allocate`, minor units, checked arithmetic, exact `sum`, and JSON amounts as strings. PostgreSQL `numeric` comes with ADR 0084 PG2; SQL Server `DECIMAL` waits for a SQL Server engine, which no ADR proposes yet | DE1 and DE2's exact JSON are implemented (experimental, 2026-12-25; ADR 0086, *DE1 as built* and *DE2: JSON as built*). Remaining: Revision 2 decided; slices DE1–DE3 land with the differential test against Python's `decimal` and a security review of the runtime code |
| 9.2 | Database transaction guarantees. Transaction blocks with isolation levels, retryable `SerializationFailure` and `Deadlock`, `CommitUnknown` and std.sqlite's idempotency `claim` exist (ADR 0083). Missing: ADR 0085's `retry N`, allowed only when the body's effects are proven safe to repeat; effect classes that tell database-local, idempotent external and irreversible external effects apart, so a body that sends a payment is never retried; a transactional outbox for effects that must follow a commit; and the same guarantees on PostgreSQL | ADR 0085's retry slice with the effect classes; an outbox recipe; a transfer recipe run against both engines with injected serialization failures and a lost connection during `COMMIT` |
| 9.3 | Money and currencies: `Money[MVR]`, with `salary + payment` refused across currencies and conversion only through an explicit rate typed by both currencies (`FxRate[USD, MVR]`, so an inverse or unrelated rate is refused), `fx.convert(payment, rate, policy:)`; a rate carries its source, time and validity where the application needs them | An ADR after B8.2 (`Self` or generic operators); a std package with ISO 4217 codes and scales; error goldens for a mixed-currency sum and a wrong-direction rate |
| 9.4 | Financial messages: std.xml ([ADR 0125](adr/0125-std-xml.md), consolidated after five reviews and refined after a sixth), then an ISO 20022 package (pacs.008, pacs.002, camt.053) on its typed decoding, with record types generated from the version-pinned XSDs (element order, choices, occurrence limits, restricted types, version namespaces) and the usage guidelines' cross-field and market rules checked separately; signatures need XML canonicalization (9.12) | ADR 0125 X1–X4 (X7 for generated types), with control totals and counts checked in the import recipe; the package validates against the pinned schemas, decodes and encodes the published samples and refuses invalid ones; typed decoding alone isn't called compliance |
| 9.5 | Sensitive data checked when compiling: a classification beside `Secret` for account numbers, PANs and personal data, which may reach a log, an error, JSON or a response only through a named `redact` or `mask` rule; std.redact for the rules | An ADR extending the `Secret` policy (ADR 0062) and checked logging (ADR 0063); error goldens for each refused path (log, print, error message, encode, response) |
| 9.6 | A ledger library on transaction blocks: double-entry postings that must balance per currency (or a stated accounting basis), unique posting identifiers, an append-only journal, idempotency keys, reversals as new postings referring to the original, balances updated in the same transaction, booked and available balances kept apart, closed accounting periods refusing postings, balances that can't go negative unless allowed, concurrent postings serialized per account, and balances reconstructible from the journal | A package with a recipe; tests for concurrent transfers, retries, a reversal, an unbalanced posting refused, a posting balanced only across currencies refused, a posting into a closed period refused, and balances rebuilt from the journal matching the stored ones |
| 9.7 | Audit and authorization: an append-only audit log separate from operational logs (std.audit) with canonical serialization, monotonic sequence numbers, a hash chain, signed checkpoints anchored outside the database, key rotation, and detection of missing and truncated records; std.policy for access rules beside ADR 0061's authorization; std.rules for deterministic business rules (no clock, randomness or I/O, checked as effects) | One ADR each; tests that a changed, missing or truncated record is detected and that a rule with an effect is refused. A hash chain alone is never called tamper-proof |
| 9.8 | Reconciliation as a library: `reconcile(left, right, by: e => e.reference)` reporting matches, duplicates, missing entries and amount differences, on hash maps and std.par, with streaming input once std.fs reads in pieces | A package; a benchmark matching millions of entries against hand-written C and Rust |
| 9.9 | Dates and business calendars: a `Date` type with no time zone; booking, value and settlement dates kept apart; month arithmetic and month-end conventions; holiday and settlement calendars loaded from versioned data (per market and currency), `add_business_days`, cut-off times, recurring schedules, end-of-day and end-of-month runs, and day-count conventions with their named variants (ACT/360, ACT/365 Fixed, 30/360 US and 30E/360) | An ADR; tests against published calendar and day-count tables |
| 9.10 | Durable workflows (research): steps that survive a restart, with retries of marked steps, human approval stages, compensation and deadlines, built on the resumable frames of ADR 0107 (`workflow name(…) { … }` is only an illustration) | A research note choosing the storage, the replay model and what makes a step safe to repeat, before any ADR |
| 9.11 | Packages, not std: ISO 8583, FIX, IBAN and BIC checks, fixed-width and CSV statements, EBCDIC | Each a package with tests on published samples |
| 9.12 | HSM (PKCS #11), mutual TLS and X.509 validation need C bindings | One ADR each, each with a security review (guidelines section 8) |
| 9.13 | Risk analytics: after B8's numeric work (generic number types, std.par over nested arrays) | Revisited when B8 lands |
| 9.14 | `std.encoding`: UTF-16 and legacy single-byte encodings (Windows-1252, ISO 8859) to and from UTF-8, for XML (ADR 0125 R5), CSV and fixed-width files | An ADR; round-trip tests against the published mapping tables |
| 9.15 | Exact numbers in checked SQL: the `sql` block checker tells exact decimal expressions from approximate ones, flags a `REAL`, `TOTAL()` or float division reaching a `decimal` column or result, an integer `SUM` that may overflow, a change of scale and rounding done by the database | An ADR 0083 amendment; error goldens for each case on SQLite and PostgreSQL |

## B10. Security assurance (owner decision 2026-12-20)

From an outside security assessment of main: the design is strong, but
confidence lags mature languages for lack of proven implementation and
tooling. These close the gaps that work, not time, can close. Changes to
section 8 paths (docs/security-guidelines.md) are security-reviewed as
usual.

| # | Item | Done when |
| --- | --- | --- |
| 10.1 | Coverage-guided fuzzing. There are no fuzz targets today; the HTTP parser has a fixed randomized test (`tests/golden/std_http_fuzz.fc`, 50,000 rounds under ASan and UBSan). Add libFuzzer targets for the lexer and parser, HTTP request parsing, JSON decoding, form decoding and the `sql` block checker, later std.xml (ADR 0125 X1) and decimal text (ADR 0086), with seed corpora and a nightly CI job. Phase 3 of docs/security-roadmap.md's checker soundness fuzzer (generated programs, debug ownership checks and ASan as the oracle) is part of this item | Targets build with Clang's `-fsanitize=fuzzer,address,undefined`; a nightly job runs each for a set time; crashes are triaged privately per SECURITY.md before any fix is described in public |
| 10.2 | Vulnerability advisories. Nothing like `govulncheck` exists. Start with advisories for the compiler, runtime, std and the bundled SQLite (with the SQLite version recorded in `fastc capabilities --json`), then `fastc audit` checking a program's reachable std functions and, once packages exist, its dependencies | An advisory format and file in the repository; `fastc audit app.fc` reporting affected reachable functions; a test with a fixture advisory |
| 10.3 | Data-race confidence. std.par runs under ThreadSanitizer in CI, but there is no compiler-level guarantee across all concurrent code. Each concurrency feature (ADR 0107, ADR 0117 P2 and later) states the race rule the checker enforces and ships with refusal goldens and TSan runs | The rule written in each concurrency ADR; refusal goldens for shared mutation; TSan jobs for every concurrent runtime path |
| 10.4 | A security fix policy. SECURITY.md fixes only the latest release. Decide whether fixes are backported for a stated period (for example the previous minor release for 90 days) and how advisories are published | SECURITY.md states the policy; the release workflow can build a patch from a maintenance branch |
| 10.5 | Independent review before 1.0: an outside audit of the runtime C, the C the compiler emits (undefined behaviour under optimization, omitted checks) and the std modules in section 8 | A scope document; findings fixed or recorded; the report summarized publicly after fixes ship |
| 10.6 | Capability security (docs/security-roadmap.md phase 4): infer what authority a program needs (files, network, environment, processes, databases), check it against a declared policy, and enforce it with Landlock and seccomp on Linux. Shares its effect inference with B9 9.2's effect classes | An ADR; `fastc explain authority app.fc` (the roadmap's name); a policy in `fastc.toml` refused when the program needs more; a sandboxed run refusing an undeclared file read and network connect |
| 10.7 | Every check accounted for ([ADR 0129](adr/0129-check-report-and-certificates.md), proposed): `fastc explain checks` lists every run-time check in a program, removed (with the rule and facts) or kept (with the missing fact and the source change that would remove it); every removal carries a certificate that a small separate checker (`crates/certify`) re-proves, and the emitter omits only accepted checks | ADR 0129's slices C0–C5, each with its own done-when; C0 and C1 first, since they change no generated code |
| 10.7a | Done 2026-12-24: ADR 0129 C0, the inventory of checks left out and what guards each (docs/optimization-inventory.md), with switches, debug re-checks and sabotage tests for ADR 0012's facts (`FASTC_RANGE_FACTS`, `FASTC_RANGE_LOOPS`) | Done |
| 10.7b | Fused, vector, symbolic and periodic integer reductions: debug builds compare the result with the checked loop's, with a sabotage value | A wrong stage interval or closed form is reported as a compiler bug |
| 10.7c | Narrowed arrays (ADR 0029): debug builds check each stored element fits its width, and a switch, with a sabotage value, covers every narrowed array | A wrong element interval is reported as a compiler bug |

## B11. Builds tuned by a profile (owner decision 2026-12-21)

Profile-guided optimization lets GCC and Clang make their inlining,
branch layout and code placement choices from a real run instead of
guesses. Fastc already hands those choices to the C compiler, so this
tunes the program with no change to Fastc's semantics, checks or
generated C. It is the measured alternative to a learned model choosing
optimizations (ADR 0129, *Alternatives considered*). The gain is not
known for Fastc programs; 11.1 measures it before anything is
documented as faster.

| # | Item | Done when |
| --- | --- | --- |
| 11.1 | PGO builds. `fastc build app.fc --profile-generate DIR` builds an instrumented binary (GCC `-fprofile-generate=DIR -fprofile-update=atomic`, so std.par threads and `serve_workers` processes count correctly; Clang `-fprofile-instr-generate`); running it writes the profile, including servers stopped by SIGTERM, which must reach the exit path that writes it. `fastc build app.fc --profile-use DIR` rebuilds with it (GCC `-fprofile-use=DIR`; Clang `-fprofile-instr-use` after `llvm-profdata merge`, refused with a message if `llvm-profdata` is missing). Release mode only; refused with `--debug` and `--fast`. The profile's hash joins the build cache key and the artifact identity (`crates/cli/src/artifact_identity.rs`), so the same source and profile give the same binary. A profile from different source warns, naming that it is stale, and the build goes on: GCC treats `-Wcoverage-mismatch` as an error by default, so the driver passes `-Wno-error=coverage-mismatch` and reports the warning itself. DIR is passed inside one argument (`-fprofile-use=DIR`), never through a shell (security guidelines section 4; the driver's C invocation is a section 8 path, so this needs a security review) | Golden suite outputs identical with and without a profile under GCC and Clang; a benchmark of `bench/` programs and one HTTP service, 30 runs each, with and without a profile, reported whatever it shows; the stale-profile warning and the refusals tested; `fastc build --help`, the agent guide and the website's build page updated; security review |
| 11.2 | std.par cutoffs from measured time. Today a call goes parallel at `FC_PAR_MAP_CUTOFF` (8192) items unless `chunk:` is given. With 11.1's profile, or a separate `fastc build --par-profile`, record each call site's time per item and choose its cutoff from that, written into the build as constants. Results don't depend on the cutoff (ADR 0117), so only speed changes | A benchmark where the measured cutoff beats the fixed one, and one where it matches it; outputs identical at every thread count; ADR 0117 amended |

## B12. Views (owner decision 2026-12-21)

| # | Item | Done when |
| --- | --- | --- |
| 12.1 | The view syntax completed and frozen ([ADR 0130](adr/0130-view-syntax.md), proposed): handlers in loops, view identity, `mut` view parameters, `on.NAME` events, `class.NAME`, browser events in client views, then the freeze | ADR 0130's slices U1–U6, each with its own done-when |
| 12.2 | Client views update only what changed. Today each event re-instantiates the view's WebAssembly module and re-renders its whole root. The compiler already knows which nodes read which state and `derive` value (derives read only earlier declarations, so the graph is acyclic), so it can emit, per handler, the list of nodes to update, with no reactive runtime: Svelte's approach, done by the compiler that already has the facts. A node whose inputs didn't change is not touched; keyed `for` loops (ADR 0130 section 2) update by key | After U1–U5. A benchmark of single-state updates, a 1,000-row keyed list with one row changed and a large static subtree, against today's whole-root rendering and against Svelte and Solid on the same pages (UI11), reported whatever it shows; identical page output with targeted updates on and off (a differential test over every client-view golden); an off switch, as every optimization has. Nothing is called faster before the benchmark says so |
| 12.3 | Rules on view state (`where`, [ADR 0128](adr/0128-contracts.md) section 5a, slice K5) | ADR 0128 K5's done-when, after K1–K3 |

## Order

B0 first, then B1 and B2 (the trials' sharpest problems), B3, B4, B5,
then B6, whose ADRs can be drafted while B1–B5 land. B7 comes in the
batch after batch 6, starting with 7.1, 7.2 and 7.3. B9's numbers name items, not an order. It is built in layers, each
needing the one before: (1) decimals (9.1), transaction effects (9.2),
streaming file reads and dates and calendars (9.9, moved earlier after
a sixth review: interest, payments and reconciliation all need value
and settlement dates); (2) formats: std.xml, `std.encoding` (9.14);
(3) security: sensitive data (9.5), TLS and certificates (9.12);
(4) domain types: money (9.3, after B8.2);
(5) integration: ISO 20022 and protocol packages (9.4, 9.11);
(6) operations: ledger, reconciliation, audit (9.6–9.8, 9.15);
(7) workflows and risk analytics (9.10, 9.13). B10 runs beside B9: 10.1 and 10.4 first, since they
need no language change; 10.6 with 9.2's effect classes; 10.5 before 1.0; 10.7 (ADR 0129) C0 and C1 any time, C2 before ADR 0128's contracts remove checks. B11 any time: it changes no semantics. B12: 12.1's U1–U5 first, then 12.2 and the freeze (U6); 12.3 after ADR 0128 K3. The compiler work each
layer needs is listed in
[research/banking-language-gaps.md](research/banking-language-gaps.md).
