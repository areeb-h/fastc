# ADR 0091: SH3, diagnostics, the formatter and module loading in Fastc

- **Status:** Proposed 2026-12-15. SH3a (diagnostics rendering) and
  SH3b (the formatter) are implemented and at parity (sections 3 and 4);
  so is SH3c's pure part, module paths, the import graph and the std and
  package path rules (section 5), symbol resolution (section 6) and
  the module loader (section 7), on `std.fs` paths
  ([ADR 0094](0094-fs-paths.md)). The prerequisite SH3a found, `min`
  and `max`, is accepted and implemented as [ADR 0092](0092-min-max.md).
- **Date:** 2026-12-15
- **Builds on:** ADR 0071 (self-hosting slices and what accepts one),
  ADR 0072 (SH2, the parser in Fastc), ADR 0074 (`std.process`,
  `std.fs`).

## Context

ADR 0071's slice SH3 is everything else `crates/syntax` does once a file
is parsed:

- **Diagnostics rendering** (`diag.rs`, about 200 lines): line and
  column lookup, the `error:` / `-->` / caret / `help:` text, the v1
  JSON form, and the edit distance behind "did you mean".
- **The formatter** (`fmt.rs`): token-gap spacing, indentation by open
  brackets, continuation lines and clause words, raw strings and `sql`
  blocks kept as written, and wrapping of over-long lists. Its result
  is accepted only if relexing it gives the same token spellings.
- **Module loading** (`module_path.rs`, `module_graph.rs`,
  `module_symbols.rs`, `packages.rs`, `std_library.rs`,
  `module_loader.rs`): resolving `import` paths to files, the import
  graph and its cycles, exported symbols, packages, and the shipped std
  sources.

They are independent of each other and of the type checker, so they
are three sub-slices, in order of size and of what they need.

## Decision

### 1. Sub-slices

| Sub-slice | Component | State |
|---|---|---|
| SH3a | `diag.rs`: rendering, JSON, edit distance, near matches | implemented, parity on 487 files, gate stage (section 3) |
| SH3b | `fmt.rs`: the formatter, on every repository source and on unformatted variants of them | implemented, parity on 487 files in five forms each, gate stage, faster than Rust (section 4) |
| SH3c | Module paths, graph, std and package path rules (pure); then symbols, and the loader with `std.fs` and packages | paths and graph at parity on 490 files, 3000 generated graphs and edge cases (section 5); symbols at parity on 507 import graphs (section 6); the loader at parity on 575 cases, 47 of them fixture trees (section 7); gate stages |

Each is accepted on ADR 0071 section 2's evidence: exact parity of a
canonical dump on every `.fc` file in the repository plus hand-written
cases, a harness shown to fail, a gate stage, and measured time.

### 2. Rust stays authoritative

A change to the output of a ported Rust component changes its Fastc
port in the same batch (AGENTS.md). Where porting shows the Rust code
doing something its domain never needs, the Rust code may be narrowed
to what both sides can state exactly, if its output on real input does
not change. SH3a did this once (section 3).

### 3. SH3a: diagnostics rendering

`compiler/syntax/diag.fc` ports `diag.rs`: `source_file` and its line
starts, `line_col` (clamped into the file; a byte inside a UTF-8
sequence counts as its first; columns count Unicode scalars),
`line_text` without its `\n` or `\r\n`, `render` (a tab before the
caret stays a tab; the caret is at least one wide; the span's end
saturates at 2^32 - 1 as Rust's `u32` does), `diagnostic_json` and
`to_json` (an empty help is `null`; control characters are `\u00xx`),
`edit_distance` and `near_match` (exactly one candidate within one
edit, for names longer than one byte).

- `crates/syntax/examples/diag_dump.rs` and `compiler/drivers/diag_dump.fc`
  print, for each file given: a diagnostic, rendered and as JSON, at
  every token's span, at every fifth token's span shifted one byte on
  (often inside a UTF-8 sequence) and reversed, and at five spans at
  and past the end of the file; messages and helps with quotes,
  backslashes, tabs, newlines, NUL, U+001F and non-ASCII text; the JSON
  array of the first three; and for up to 200 distinct identifiers of
  the file, its near match among them and its edit distance to the next.
- `scripts/self-host-diag.sh` builds both, compares them on every `.fc`
  file plus the cases in `tests/self-host/diag/` (an empty file, only
  newlines, tabs, CRLF and `\r\r\n` endings, lone `\r` endings, text in
  several scripts including `¿`, `ÿ` and U+FFFF, whose UTF-8 holds the
  byte 0xBF, and malformed source), and with `--timing` times both. It
  is the gate's "Self-hosted diagnostics" stage.

**Narrowed in Rust:** `edit_distance` compared `char`s lowercased with
Unicode rules. Its inputs are identifiers and module paths, which the
lexer keeps ASCII, and Fastc's `str.lower()` is ASCII only (Unicode since
ADR 0122; `ascii_lower()` keeps the old mapping). It now
compares bytes lowercased as ASCII, which gives the same distance for
every name the compiler can suggest.

**Found and fixed: no `min` or `max`.** The renderer clamps offsets and
the edit distance takes a three-way minimum. Rather than a third copy
of local helpers (the parser had two), numbers gained `a.min(b)` and
`a.max(b)` ([ADR 0092](0092-min-max.md)); `parser.fc` dropped its
helpers for them, at unchanged parity.

**Evidence (2026-12-15, this container: 4 cores, Linux 6.18, GCC 13.3,
rustc 1.97; informal):**

- Parity: 474 of 474 files gave identical dumps (87 MB a side over the
  whole repository); 487 of 487 with SH3b's cases.
- The harness fails when it should. Each change below, made alone to
  `diag.fc`, failed the comparison: a tab before the caret written as
  a space (3 files differ), control characters escaped from 0x1F
  rather than 0x20 (474), `\r` left on a line (3), near matches within
  two edits (351), a zero-wide caret allowed (474). Treating 0xBF as
  not a continuation byte first survived; the `unicode.fc` case gained
  `¿`, `ÿ` and U+FFFF, and it then failed (1). All were reverted.
- Time, every non-case file (438) in one process, lexing, rendering
  and printing, best of 3: **Rust 582 ms, Fastc 931 ms**. Rust is
  faster. Most of the dump is string building and printing of 87 MB;
  rendering is not on any hot path of the compiler, which renders only
  the diagnostics it reports. Recorded as research, as ADR 0071 allows.

### 4. SH3b: the formatter

`compiler/syntax/fmt.fc` ports `fmt.rs` whole: spacing in the gaps
between tokens (none before `,` `:` `)` `]` `.` and after `(` `[` `.`;
one after `,` and `:` and around `=` `==` `!=` `->` `=>` `+=` `-=`),
then indentation, list wrapping and indentation again, the result kept
only if it relexes without a diagnostic to the same spellings. The
indentation counts the distinct lines of the brackets open at a line's
start, one deeper for a line starting with `.` or `|`, after a line
ending in `=`, or starting with a type's clause word at the top level;
the lines of strings and `sql` blocks are kept as written; runs of blank
lines become one. A single-line `[` list of several elements whose line
is over 100 characters gets one element a line, the outermost of nested
ones, never one attached to a name or holding a `#`.

*Amended 2026-12-19 (docs/next-batches.md B3.4):* list wrapping became
line wrapping, in `fmt.rs` and the port together. On a line whose code
(up to its last token, so not a comment after it) is over 100
characters, one place a pass, in this order: a sum type's cases one a
line starting with `|`; a method chain at the line's own depth, one call
a line starting with `.`; the leftmost outermost `(…)` or `[…]` group
with a comma, one element a line; a deeper chain. Passes repeat, at most
32, until nothing changes. Never wrapped: brackets attached to a name,
braces, a group before `=>`, a group holding `#` or a line end, and a
group whose closer is followed by more than the closers of brackets
opened before it on its line. Long conditions and strings stay on one
line. `scripts/self-host-fmt.sh` compares all 785 sources, and
`tests/self-host/fmt/wrapping.fc` holds each case.

*Amended 2026-12-30:* in a wrapped group, plain elements next to each
other share a line while it stays within 100 characters. An element with
brackets, or with a name or a type (`limit: 5`, a parameter), has a line
of its own, so tables of calls, record fields and parameters read one a
line as before. Groups that already hold line ends aren't joined, so a
formatted file stays as it is. Changed in `fmt.rs` and the port
together; `scripts/self-host-fmt.sh` compares all 1,527 sources.

The Rust code trims lines with `str::trim`, which removes Unicode white
space; Fastc's `trim` removes ASCII white space only. The port has its
own `trim` over the same set (U+0085, U+00A0, U+1680, U+2000 to U+200A,
U+2028, U+2029, U+202F, U+205F, U+3000 besides ASCII), so a comment
ending in a no-break space formats the same. This is the Rust
behaviour stated exactly, not a gap: a string's `trim` stays ASCII.

- `crates/syntax/examples/fmt_dump.rs` and `compiler/drivers/fmt_dump.fc`
  print, for each file given, the formatted text of five forms: the
  file, the file formatted twice, every line's indentation removed,
  `, `, ` = ` and `: ` without their spaces, and the indentation doubled
  with two trailing spaces and CRLF endings. So every file gives the
  formatter work, and an idempotence failure on either side shows.
- `scripts/self-host-fmt.sh` compares them on every `.fc` file plus
  the cases in `tests/self-host/fmt/` (long lists, nested, attached,
  commented and non-ASCII ones; a list after a name and a space;
  clause words; continuation lines; `sql` blocks, raw strings and
  multi-line interpolation; trailing Unicode white space; blank-only,
  empty, CRLF, lexically invalid and unterminated files), and with
  `--timing` times both. It is the gate's "Self-hosted formatter" stage.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 485 of 485 files, five forms each, identical (3.8 MB a side)
  on the first complete run; 487 of 487 as the repository stood at the
  commit.
- The harness fails when it should. Each change below, made alone to
  `fmt.fc`, failed the comparison: wrapping at 101 characters; `layout`
  dropped from the clause words; no continuation after `=`; U+0085 not
  white space; spacing before `.` and around operators after the token
  dropped; `sql` lines indented; an attached `[` wrapped (this first
  survived; `lists.fc` gained a list after a name and a space, and it
  then failed); inner lists kept when an outer one wraps; blank runs of
  two kept; every open bracket counted rather than every line; U+3000
  not white space; lists holding `#` wrapped. All were reverted. A
  change to a comment survived, as it should.
- Time, the 440 non-case files, five forms each, in one process, best
  of 5 (`scripts/self-host-fmt.sh --timing`, a quiet machine): **Rust
  508 ms, Fastc 363 ms**. While other tests ran: Rust 561, Fastc 522.
  The Fastc formatter is faster mostly because the Fastc lexer is
  (section 3 of ADR 0071): formatting lexes each text three times.

### 5. SH3c: module paths, the graph, std and package paths

`compiler/syntax/modules.fc` ports what module loading decides without
touching the file system:

- `module_path.rs`: `parse_path` (ASCII identifier segments, no keyword,
  `import` or `export`; at most 4096 bytes and 64 segments, failing with
  `Empty`, `TooLong` or `InvalidSegment` in the Rust order),
  `qualified` and `relative_file`. The keyword test is the lexer's own,
  exported from `lexer.fc` as `is_keyword`.
- `module_graph.rs`: `dependency_order` (an explicit-stack depth-first
  walk; `Budget` for too many nodes, edges or too deep a chain, checked
  where Rust checks them, `InvalidTarget` and `Cycle` with the loop's
  nodes) and `affected_modules`.
- `std_library.rs` and `packages.rs`, their path rules: which imports
  name std and which std module (`std.net`, not `std` or `std.net.tcp`),
  `<std>/name.fc` and `<pkg>/name/…` paths, `is_std`, `is_package`,
  `package_of`, `source_name`, `module_key`, and the help for a missing
  std module (through SH3a's `near_match`). Paths are strings joined
  with `/`, as the Rust `Path`s print on Unix; a path is under a prefix
  a whole component at a time, as `Path::starts_with` is.

To be called from the reference dump, `std_library::std_import` and
`missing_help` and `packages::package_path` became `pub`; nothing else
in the Rust code changed.

- `crates/syntax/examples/modules_dump.rs` and `compiler/drivers/modules_dump.fc`
  take every line of each file given, and every space-separated word of
  it, as a candidate module path (at most 400 distinct per file), and
  print its parse and its file, std and package answers; then edge-case
  paths (keywords, empty segments, separators, non-ASCII, NUL, the 64
  segment and 4096 byte limits, misspelled std modules, `<std>` and
  `<pkg>` themselves, the root) and 3000 import graphs from a fixed
  pseudo-random sequence, ordered and invalidated under random limits.
  On the repository that is about 10,600 valid paths and 38,000 invalid
  ones; the graphs give 1,239 orders, 1,401 budget failures, 312 cycles
  and 48 invalid targets.
- `scripts/self-host-modules.sh` compares them on every `.fc` file and
  is the gate's "Self-hosted module paths" stage.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 490 of 490 files identical (3.4 MB a side) on the first run.
- The harness fails when it should. Each change below, made alone to
  `modules.fc`, failed the comparison: the byte limit at 4097; the
  segment limit at 65; `export` allowed as a segment; `_` refused in a
  segment, first or later; a chain one deeper allowed, by height or by
  stack; an edge to the node count accepted; a depth of 0 not refused
  for a nonempty graph; `std.net.tcp` taken as a std module; a missing
  check of the changed list's length; a package name cut one byte
  short. Two first survived: `<std>` itself not under `<std>`, and the
  root's own key; the dump gained those paths, and both then failed.
  Ending a cycle with its first node rather than the repeated one
  survived, as it must: they are the same node. All were reverted.
- Time, the 443 non-case files in one process: Rust 53 ms, Fastc 76 ms.

### 6. SH3c: symbol resolution

`compiler/syntax/symbols.fc` ports `module_symbols.rs`: `resolve` (local
definitions and overloads, exports and their counts, the partial-export
check in name order, imports whole or by name, with every error message
and help, including `not_importable`'s variant and not-exported cases),
`lookup` (plain and qualified, all five errors) and `stable_key`. The
tables are maps with their key lists beside them; the dump sorts the
keys, as Rust's `BTreeMap` iterates (Fastc sorts strings by bytes).

The resolver reads a parsed module, so the port also reads one:
`module_info` takes functions, types, sum variants, imports and exports
from the Fastc parser's tree (ADR 0072), and adds the hidden function
for every parameter and field default (`defaults.rs`: functions first,
with the `nth` of functions sharing a name, then records and variants).
View expansion (`ui::expand`) is not ported, so a module with a view is
not summarized and its graph is skipped on both sides.

- `crates/syntax/examples/symbols_dump.rs` and `compiler/drivers/symbols_dump.fc`
  build each file's import graph with a small loader they share
  (imports from the file's folder, `std.X` from `std/X.fc`; no canonical
  paths, packages or overlays, which are the loader's to port), print
  each module's summary counts, then `resolve`'s first error or the
  tables in name order, `lookup` of up to 25 names under every
  qualifier and kind, and stable keys.
- `scripts/self-host-symbols.sh` compares them on every `.fc` file plus
  the cases in `tests/self-host/symbols/` (a name defined twice, an
  import clashing with a definition, a variant of an exported and an
  unexported type, a missing name, a module imported twice, two partly
  exported overload groups, overloads and variants with defaults), and
  is the gate's "Self-hosted symbols" stage.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 507 of 507 files identical (6 MB a side; first run on 499
  files identical too). Of the graphs, 437 resolve, 126 of them across
  modules; 61 are skipped for a syntax error or a view; 9 for a module
  that isn't there.
- The harness fails when it should. Each change below, made alone to
  `symbols.fc`, failed the comparison: a default's `nth` dropped from
  its name or always 0; every parameter given a default function;
  variant and record defaults left out; overload groups checked in
  declaration order rather than name order (this first survived; the
  `partial_two.fc` case was added and it then failed); the
  partial-export, builtin, defined-here, imported-twice and variant
  checks removed; the variant help always naming the type as exported;
  a qualifier that names a local accepted; a module where a definition
  was wanted reported as unknown; the kind check removed; whole and
  listed imports swapped; an export listed twice. Three changes
  survived and must: treating any function after a local as an
  overload (functions always precede types), and two checks on import
  targets that a loaded graph always satisfies. All were reverted.
- Unreachable from parsed source, and so not compared: `exported but
  not defined`, `exported twice`, `invalid import graph` and `invalid
  import target` guard graphs built by hand; the parser always pairs an
  export with its definition.
- Time, the 448 non-case files in one process (load, parse, resolve,
  print): Rust 487 ms, Fastc 369 ms.

### 7. SH3c: the module loader

`compiler/syntax/loader.fc` ports `module_loader.rs`: `load` and
`load_overlays`, reading each module (overlays first, then the file's
kind, its bytes, the source budget and UTF-8 with Rust's error text),
`resolve_source` (canonical paths, the in-memory entry beside a missing
file and its refusal of dangling links, containment by component, not
a file), the edge and node budgets, std modules (one-level names, the
reserved project `std/` folder, near-match help), packages (their
roots and graph paths under `<pkg>`, the clash, undeclared and
package-to-package rules), the cycle message with its line numbers,
and `Display` and `located` with every message and help. It stands on
ADR 0094: `fs.entry`, `fs.link_entry`, `fs.canonical`, and `fs.code`
and `fs.describe` for `"{text} (os error N)"`. Rust paths are mirrored
by string helpers: `join` (an absolute path replaces), component-wise
`starts_with`, `parent` and `file_name`.

Modules are parsed by the Fastc parser; its lexer and parser
diagnostics, capped and sorted by start as `parse_module` does, make
the syntax error. View expansion is not ported, but the import it adds
(`std.html`, whole, with an empty span at the first view) is, so the
graph has the same edges.

- `crates/syntax/examples/loader_dump.rs` and `compiler/drivers/loader_dump.fc`
  read the same case file (root, entry, limits, dependencies, packages,
  overlays) and print each module's path, size and imports (whole or by
  name, span, target) and the order, or the error's `Display`, where it
  is located and its diagnostics. The Fastc dump is given the embedded
  std modules' names and reads their sources from `std/`, the files
  `STD_SOURCES` embeds. A graph with a view, or an error located in a
  file with one, prints `skip view` on both sides: expansion can add
  diagnostics the port does not make.
- `scripts/self-host-loader.sh` takes every repository `.fc` file as an
  entry from its own folder, and builds 47 fixture trees: missing
  modules and entries, a missing root, a link out of the project, a
  dangling link (also under an overlay), invalid and incomplete UTF-8,
  a folder where a module or an overlay is wanted, a path through a
  file (`ENOTDIR`), cycles, the node, edge, depth and byte budgets
  (also the edge budget ahead of a failing import), syntax errors, std
  misuse, packages with their rules, and overlays (an unsaved entry, a
  replaced module, duplicates, outside the root, over the count and
  byte budgets). An unreadable file is a case only when not run as
  root. It is the gate's "Self-hosted module loader" stage.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 575 of 575 cases identical (528 repository files, 47
  fixtures; 2 skipped for views), on the first run of the first 45
  fixtures once the dump compiled.
- The harness fails when it should. Each change below, made alone to
  `loader.fc`, failed the comparison: `errno` for `os error`; the
  incomplete UTF-8 index one later; containment not checked; a
  duplicate overlay accepted; cycle lines one later; a missing module
  reported as unreadable. Three first survived, all for want of a case:
  the folder check (only an overlay at a folder's path reaches it), the
  edge budget one larger (only an import failing after the budget shows
  it) and every import taken as whole (the dump didn't print it). The
  fixtures and the dump field were added and all three then failed. All
  were reverted.
- Time, the 575 cases in one process (load, read, parse, print): Rust
  494 ms, Fastc 288 ms.

## Consequences

- The Fastc compiler now renders its own diagnostics and formats its
  own sources as the shipped one does; SH4's checker port can report
  through it. `compiler/syntax/fmt.fc` formats itself unchanged.
- Numbers have `min` and `max` for every Fastc program, not only for
  the self-hosted compiler.
- Two more gate stages; each builds one example and one Fastc program
  and took under 10 s with the compiler already built.
