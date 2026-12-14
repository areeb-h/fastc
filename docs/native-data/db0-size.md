# DB0: SQLite size in the compiler and in applications

- **Status:** measurement, 2026-12-14. Nothing here ships: the compiler on
  `main` does not link SQLite, and no capability changes.
- **For:** [ADR 0083](../adr/0083-native-data.md) (proposed, on branch
  `claude/adr-0083`), section *Compiler size*, section 7 (*Engine versions
  differ between compile time and run time*) and the DB0 row of *Slices
  and acceptance criteria*.
- **Repeat with:** `bash bench/data/sqlite-size.sh [work dir]`
  (helpers: `bench/data/sqlite_probe.rs`, `bench/data/sqlite_probe_build.rs`,
  `bench/data/sqlite-sandbox.c`). Raw output of the recorded run is quoted
  below.

## Verdict

ADR 0083 bound: under 1.0 MB more installed and under 0.4 MB more
download, with the amalgamation built `-Os` with the `OMIT` options.

**Within the bound, with the trimmed configuration** (second run, same
machine, its own baseline of 6,900,488 B stripped and 2,808,937 B
archived):

| Variant | Installed delta | Installed | Download delta | Download |
| --- | --- | --- | --- | --- |
| `-Os` + column metadata + trim (**the configuration DB3 builds**) | +708,472 B (0.708 MB) | **pass** | +389,331 B (0.389 MB) | **pass**, 10,669 B to spare |
| `-Os` + column metadata, second run | +735,136 B | pass | +404,833 B | fail |

"Trim" adds `SQLITE_OMIT_UTF16`, `SQLITE_OMIT_COMPLETE`,
`SQLITE_OMIT_GET_TABLE`, `SQLITE_OMIT_TRACE`, `SQLITE_OMIT_WAL` and
`SQLITE_UNTESTABLE`: APIs the closed-off schema database never calls (it
is in memory, so it has no WAL), none of which changes the SQL SQLite
accepts, so the checker still parses what applications' SQLite runs. The
probe gave the same output with and without them. The margin is thin
(2.7% of the bound): DB3 reports the archive delta in CI, and anything
that would cross the bound needs the component ADR first.

First run, before trimming:

| Variant | Installed delta | Installed | Download delta | Download |
| --- | --- | --- | --- | --- |
| `-Os` + column metadata (the ADR's configuration) | +735,136 B (0.735 MB) | **pass** | +404,880 B (0.405 MB) | **fail**, by 4,880 B (1.2%) |
| `-Os`, no column metadata | +732,256 B (0.732 MB) | **pass** | +403,760 B (0.404 MB) | **fail**, by 3,760 B |
| `-O2` + column metadata | +1,029,088 B (1.029 MB) | **fail** | +554,159 B (0.554 MB) | **fail** |
| `-O2`, no column metadata | +1,024,992 B (1.025 MB) | **fail** | +550,667 B (0.551 MB) | **fail** |

- **Installed size passes** at `-Os` with about 0.27 MB to spare
  (0.29 MB trimmed).
- **Download size failed** untrimmed, narrowly: 0.405 MB against 0.4 MB
  (decimal megabytes, as the ADR writes the bound; 0.386 MiB). For
  information: the same binaries packed with `xz -9` grow by 349,140 B
  and the whole archive is smaller than today's `.tar.gz`; `gzip -9`
  does not help (+404,837 B). Neither is what `distribution.yml` does.
- **Column metadata is nearly free:** `SQLITE_ENABLE_COLUMN_METADATA`
  costs 2,880 B installed and 1,120 B downloaded at `-Os`.
- **`-O2` instead of `-Os`** costs about 0.29 MB installed and 0.15 MB
  downloaded more, and fails both bounds.
- **The sandbox works with one correction:** with
  `SQLITE_DEFAULT_MEMSTATUS=0` (as the task's flag list asks) the 256 MiB
  hard heap limit is **not enforced**. The checker must call
  `sqlite3_config(SQLITE_CONFIG_MEMSTATUS, 1)` before SQLite initializes,
  or drop that compile option. DB3 makes the call, which adds no code
  (memory statistics are compiled in either way; the option only sets
  their default). Everything else held (see *Sandbox*).
- **Applications:** linking the same amalgamation statically adds 725,808 B
  (0.726 MB) to a stripped std.sqlite program, and frees it from the system
  library (here 3.45.1, ten minor versions behind the compiler's 3.55.0).

## Versions and machine

| What | Version |
| --- | --- |
| SQLite amalgamation | 3.55.0, source id `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985` |
| Its origin | crates.io `libsqlite3-sys` 0.41.0 (`sqlite3/sqlite3.c`, the file its `bundled` feature compiles), crate sha256 `7afda52a0fe64b054cb7027592478e1121f85e3a81cb767e9920eeb4578572aa` |
| System SQLite (`sqlite3_libversion`) | 3.45.1 (`2024-01-30 16:01:20 e876e51a…`), Ubuntu `libsqlite3-0` 3.45.1-1ubuntu2.9, `libsqlite3.so.0.8.6` 1,468,440 B |
| Rust | rustc 1.97.0 (2d8144b78 2026-07-07), cargo 1.97.0 |
| C | gcc 13.3.0 (Ubuntu 24.04), GNU ld 2.42, musl 1.2.4-2 (`musl-gcc`) |
| Machine | Linux x86_64, 4 CPUs, 15 GB |
| Compiler source | `crates/` as at `a2ad266` (the measured revision adds only `bench/data/`) |

Only the build script (`build.rs`) compiled the amalgamation; no crate was
added, so `Cargo.lock` is unchanged and `--locked` still applies. The
crate was downloaded only for its `sqlite3.c`/`sqlite3.h`.

## Method

### 1. The compiler

For each variant, `sqlite-size.sh`:

1. extracts the revision with `git archive` into a scratch directory (the
   checkout is never modified);
2. for SQLite variants, adds `bench/data/sqlite_probe_build.rs` as
   `crates/cli/build.rs` (compiles `sqlite3.c` with the variant's flags
   with `cc`, archives it with `ar`, links it statically) and
   `bench/data/sqlite_probe.rs` as `crates/cli/src/sqlite_probe.rs`, called
   first in `main` when `FASTC_SQLITE_PROBE` is set;
3. builds, strips and packs exactly as `.github/workflows/distribution.yml`
   does:

   ```sh
   cargo build --release --locked -p fastc --no-default-features
   cp target/release/fastc dist/fastc
   strip dist/fastc
   tar -C dist -czf dist/fastc-linux-x86_64.tar.gz fastc
   ```

   (release profile from the workspace `Cargo.toml`: `debug = 1`, removed
   by `strip`), with a fresh target directory, timing the build;
4. runs the probe, which checks that the linked SQLite works.

The probe calls, so the linker keeps their code: `sqlite3_config`
(`MEMSTATUS`), `sqlite3_libversion`, `sqlite3_open_v2` on
`file:/check?vfs=memdb`, `sqlite3_db_config` (`DEFENSIVE`,
`TRUSTED_SCHEMA`, `DQS_DML`, `DQS_DDL`), `sqlite3_limit` (`ATTACHED` 0),
`sqlite3_hard_heap_limit64`, `sqlite3_set_authorizer`,
`sqlite3_progress_handler`, `sqlite3_exec` (a `STRICT` migration),
`sqlite3_prepare_v3` (`PERSISTENT`), `sqlite3_stmt_readonly`,
`sqlite3_bind_parameter_count`/`_name`, `sqlite3_column_count`/`_name`/
`_decltype`, and with column metadata `sqlite3_column_database_name`/
`_table_name`/`_origin_name` and `sqlite3_table_column_metadata`, then
`sqlite3_finalize`, `sqlite3_close`, `sqlite3_errmsg`. Preparing pulls in
the parser and code generator, which reference every built-in function
(JSON included), so nearly the whole engine is kept; the delta also holds
the probe's few lines of Rust, which a real checker would replace with
its own.

**SQLite flags.** Common to every variant:

```
-DSQLITE_OMIT_LOAD_EXTENSION -DSQLITE_OMIT_SHARED_CACHE -DSQLITE_OMIT_DEPRECATED
-DSQLITE_THREADSAFE=0 -DSQLITE_DEFAULT_MEMSTATUS=0
-fPIC -ffunction-sections -fdata-sections
```

plus `-Os` or `-O2`, and `-DSQLITE_ENABLE_COLUMN_METADATA` where named.
`SQLITE_OMIT_PROGRESS_CALLBACK` is not set (the checker needs the progress
handler). JSON functions are kept (built in since 3.38; `SQLITE_OMIT_JSON`
not set). No FTS3/4/5, RTREE or geopoly: none is enabled by default in the
amalgamation, and none was enabled. The memdb VFS is on by default
(`SQLITE_OMIT_DESERIALIZE` not set). `-ffunction-sections -fdata-sections`
match what the `cc` crate passes (and so what `libsqlite3-sys` would do),
letting rustc's `--gc-sections` drop unused functions.

### 2. Applications

The program is `examples/applications/todos.fc` as of commit 0ecc936
(open `:memory:`, create a table, insert, update, delete, query); DB1
later rewrote it with `sql { … }` blocks, so a rerun measures a
different program. `fastc build` compiles the runtime
and the program with `$CC` and links with `-lsqlite3` (from
`std/sqlite.fc`: `extern "sqlite3.h" link "sqlite3"`; flags in
`crates/cli/src/main.rs` `build_c`/`cflags`: release `-O3`,
`-ffunction-sections -fdata-sections`, `-Wl,--gc-sections`, `-pie`).
To link the amalgamation instead, no compiler change is needed: the script
sets `CC` to a wrapper that adds `-I <amalgamation dir>` (so `sqlite3.h`
comes from 3.55.0) and replaces the argument `-lsqlite3` with the path of
a static archive, as `bench/http/exit.sh` wraps `musl-gcc -static`:

```sh
#!/usr/bin/env bash
args=()
for a in "$@"; do
    if [[ "$a" == -lsqlite3 ]]; then args+=("/path/libsqlite3-glibc.a"); else args+=("$a"); fi
done
exec cc -I /path/to/amalgamation "${args[@]}"
```

The archive is `sqlite3.c` built with the compiler's main variant flags
(`-Os`, the common flags, column metadata, `-fPIE -ffunction-sections
-fdata-sections`), with `cc` for (b) and `musl-gcc` for (c); (c)'s
wrapper runs `musl-gcc -static`. Each build uses its own `FASTC_CACHE`
so runtime objects are not shared between C libraries. Each binary is
stripped, run, and its output compared with (a)'s; all three printed the
same lines.

### 3. Sandbox

`bench/data/sqlite-sandbox.c`, linked to the same `-Os` object, opens
`file:/migrations?vfs=memdb` (`SQLITE_OPEN_URI`), sets `DEFENSIVE` on,
`trusted_schema` off, double-quoted strings off, `SQLITE_LIMIT_ATTACHED`
0, a 256 MiB hard heap limit and a progress handler (every 1,000 VM steps)
that stops after a 10 s deadline, then runs each check. The authorizer
denies `SQLITE_ATTACH`, `SQLITE_DETACH`, every `SQLITE_PRAGMA` except
`table_info`, `table_xinfo`, `index_list`, `index_info` and
`foreign_key_list`, and `SQLITE_FUNCTION` for `load_extension`. ATTACH is
tried once before the authorizer is installed (limit alone) and once
after. It runs twice: with `SQLITE_CONFIG_MEMSTATUS` 0 (the compile-time
default chosen above) and 1.

## Results

### Compiler (stripped binary and release archive)

| Build | Stripped `fastc` | Archive `.tar.gz` | Cold `cargo build --release` |
| --- | --- | --- | --- |
| v0.2.4 as released (CI, for reference) | 6,957,016 | 2,836,280 | – |
| Baseline, this machine | 6,900,488 | 2,808,895 | 36.6 s |
| `-Os` + column metadata | 7,635,624 | 3,213,775 | 42.1 s |
| `-Os` | 7,632,744 | 3,212,655 | 41.0 s |
| `-O2` + column metadata | 7,929,576 | 3,363,054 | 41.1 s |
| `-O2` | 7,925,480 | 3,359,562 | 41.1 s |

Deltas against the baseline built on the same machine (the local baseline
is 56,528 B smaller than the released binary because of the newer Rust
toolchain; deltas are compared, not absolute sizes):

| Variant | Installed delta | MB | MiB | Download delta | MB | MiB |
| --- | --- | --- | --- | --- | --- | --- |
| `-Os` + column metadata | 735,136 | 0.735 | 0.701 | 404,880 | 0.405 | 0.386 |
| `-Os` | 732,256 | 0.732 | 0.698 | 403,760 | 0.404 | 0.385 |
| `-O2` + column metadata | 1,029,088 | 1.029 | 0.981 | 554,159 | 0.554 | 0.528 |
| `-O2` | 1,024,992 | 1.025 | 0.978 | 550,667 | 0.551 | 0.525 |

Other packings of the same stripped binaries (information only; not the
release format):

| Build | `gzip -9` | `xz -9` |
| --- | --- | --- |
| Baseline | 2,792,772 | 1,914,432 |
| `-Os` + column metadata | 3,197,609 (+404,837) | 2,263,572 (+349,140) |
| `-Os` | 3,194,764 (+401,992) | 2,262,104 (+347,672) |
| `-O2` + column metadata | 3,344,933 (+552,161) | 2,382,820 (+468,388) |

**Build time.** One cold build per variant, run one after another on 4
CPUs: SQLite adds about 4.5 to 5.5 s (12–15%) to a cold release build;
the C compile runs in the build script, in parallel with the Rust crates
(`sqlite3.c` alone at `-Os`: 18.8 s on one core, measured separately).
Single samples; an earlier baseline run on a cold disk cache took 73.5 s,
so treat these as rough.

The probe in the `-Os` + column metadata build printed:

```
sqlite 3.55.0
readonly 1 params 1 :id
column id INTEGER main.books.id
column title TEXT main.books.title
column a - -.-.-
books.title TEXT notnull 1 pk 0
```

(`a` is `json_extract(...)`: no declared type and no origin, as expected.)

### Applications (todos.fc, stripped)

| Build | Unstripped | Stripped | Delta vs (a) | Needs at run time |
| --- | --- | --- | --- | --- |
| (a) dynamic, system `libsqlite3` 3.45.1 | 83,712 | 72,792 | – | `libsqlite3.so.0` (1,468,440 B), `libm`, `libc` |
| (b) static amalgamation 3.55.0, glibc | 890,872 | 798,600 | +725,808 B (0.726 MB, 0.692 MiB) | `libm`, `libc` |
| (c) fully static, musl, amalgamation 3.55.0 | 903,656 | 802,064 | +729,272 B (0.729 MB, 0.695 MiB) | nothing |

(b) and (c) contain the amalgamation's source id; (a) does not. (c)
includes musl's libc as well, so it is the whole program in 0.80 MB.

### Sandbox

Both runs, deadline 10 s:

| Check | MEMSTATUS 0 | MEMSTATUS 1 |
| --- | --- | --- |
| Open `file:/migrations?vfs=memdb` and `file::memory:` | ok | ok |
| `CREATE TABLE … STRICT` (a migration) | runs | runs |
| `ATTACH '<real path>'`, limit only | refused: `too many attached databases - max 0`; no file | same |
| `VACUUM INTO '<real path>'`, limit only | refused: `too many attached databases - max 0`; no file | same |
| `ATTACH '<real path>'`, limit + authorizer | refused: `not authorized` (authorizer denied); no file | same |
| `VACUUM INTO '<real path>'`, limit + authorizer | refused: `authorization denied`; no file | same |
| `SELECT load_extension('x')` | refused: `no such function: load_extension` (omitted at compile time; the authorizer is never asked) | same |
| `PRAGMA writable_schema=ON` (not listed) | refused: `not authorized` | same |
| `PRAGMA table_info(books)` (listed) | runs | runs |
| `UPDATE sqlite_schema …` | refused by `DEFENSIVE`: `table sqlite_master may not be modified` | same |
| Endless recursive CTE | stopped by the progress handler: `SQLITE_INTERRUPT` after 10.00 s | same |
| One 400 MB value (`group_concat`), heap limit 256 MiB | **not stopped**: succeeded, peak RSS 393,284 KiB, `sqlite3_memory_highwater` 0 | stopped: `SQLITE_NOMEM`, peak RSS 258,884 KiB, high water 262,400,352 B |

Files left in the scratch directory after both runs: 0.

**Finding:** SQLite checks the hard heap limit only while it keeps memory
statistics: in 3.55.0's `sqlite3Malloc` and `sqlite3Realloc`, the limit
is checked in the branch taken when `sqlite3GlobalConfig.bMemstat` is set
(`mallocWithAlarm`); otherwise allocation goes straight to the
allocator. `SQLITE_DEFAULT_MEMSTATUS=0` turns them
off, so `sqlite3_hard_heap_limit64` is accepted and reported but does
nothing. DB3 must either call `sqlite3_config(SQLITE_CONFIG_MEMSTATUS, 1)`
before the first `sqlite3_initialize`/open (what the probe and the second
run do) or build without `SQLITE_DEFAULT_MEMSTATUS=0`; the size effect of
the option is not separately measured here. ADR 0083's DB3 acceptance
("a migration trying ATTACH, load_extension or an endless query fails
within the limits") should include a memory test like the one above.

## Raw output

Recorded run (`bash bench/data/sqlite-size.sh`, 2026-12-14T20:42Z), lines
as written to `results.txt`:

```
compiler baseline: stripped 6900488 bytes, archive 2808895 bytes, cold build 36.6 s
compiler Os+colmeta: stripped 7635624 bytes, archive 3213775 bytes, cold build 42.1 s
compiler Os: stripped 7632744 bytes, archive 3212655 bytes, cold build 41.0 s
compiler O2+colmeta: stripped 7929576 bytes, archive 3363054 bytes, cold build 41.1 s
compiler O2: stripped 7925480 bytes, archive 3359562 bytes, cold build 41.1 s
app dynamic: unstripped 83712 bytes, stripped 72792 bytes
app static-amalgamation: unstripped 890872 bytes, stripped 798600 bytes
app musl-static-amalgamation: unstripped 903656 bytes, stripped 802064 bytes
system library: /usr/lib/x86_64-linux-gnu/libsqlite3.so.0.8.6, 1468440 bytes
system sqlite3_libversion: 3.45.1 2024-01-30 16:01:20 e876e51a0ed5c5b3126f52e532044363a014bc594cfefa87ffb5b82257ccalt1
```

The `gzip -9`/`xz -9` figures were taken by hand from the same run's
stripped binaries (`gzip -9c fastc | wc -c`, `xz -9c fastc | wc -c`); the
script does not produce them.

## Measured again at DB3

Built as `distribution.yml` builds (fresh target directory each, same
machine and toolchain as above): `v0.2.4` against `claude/db3` at
`924deb9`, which links SQLite with the trimmed `-Os` configuration
(`crates/data/build.rs`).

| Build | Stripped `fastc` | Archive `.tar.gz` |
| --- | --- | --- |
| `v0.2.4` | 6,900,488 | 2,808,988 |
| `claude/db3` | 8,070,616 | 3,387,968 |
| Delta | +1,170,128 | +578,980 |

That delta is not SQLite's: it also holds every Rust change since v0.2.4
(the DB1 to DB3 checker, `crates/data`, ADR 0082, L1 string headers and
SH2c), 34 commits and about 300,000 inserted lines under `crates/`, most
of them the vendored amalgamation. SQLite's own share, measured from the
object the build links (`sqlite3.o`: 642,287 B text and 17,298 B data
before section garbage collection), linked whole into a stripped shared
object and less an empty one:

| What | Installed | `gzip` |
| --- | --- | --- |
| SQLite, as linked by DB3 | +717,528 B (0.718 MB) | +392,352 B (0.392 MB) |
| DB0's trimmed probe, for comparison | +708,472 B | +389,331 B |

**Verdict: SQLite stays within ADR 0083's bound** (under 1.0 MB installed,
under 0.4 MB download) by this measurement, with about 7.6 kB of download
to spare. The shared object carries symbol tables a static link does not,
so these figures slightly overstate SQLite's share. The bound covers SQLite
alone; the rest of the growth is compiler code and is not held to it. The
download margin is still thin: any further SQLite option or upgrade needs
measuring before it lands.

## Notes and limits

- The ADR quotes today's installed size as 6.93 MB; the v0.2.4 binary is
  6,957,016 B (6.96 MB, 6.63 MiB). The bound is a delta, so this does not
  change the verdict.
- The download verdict depends on gzip at its default level as
  `distribution.yml` uses it; the margin (under 5 kB) is smaller than the
  difference a toolchain or SQLite release could make, so it was
  measured again when DB3 was built (see *Measured again at DB3*).
- Only x86_64 Linux was measured, the only platform `distribution.yml`
  builds.
- Further `OMIT` options (for example `SQLITE_OMIT_AUTOINIT`,
  `SQLITE_OMIT_TRACE`, `SQLITE_OMIT_UTF16`, `SQLITE_OMIT_COMPLETE`,
  `SQLITE_OMIT_GET_TABLE`) might recover the 4,880 B; none was tried, and
  some are documented as unsupported with the prebuilt amalgamation.
