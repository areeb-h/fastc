# SQLite inside the compiler (ADR 0083 DB3)

`sqlite3.c` and `sqlite3.h` are SQLite 3.55.0's amalgamation, unchanged:
source id `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`,
taken from crates.io `libsqlite3-sys` 0.41.0 (`sqlite3/`, crate sha256
`7afda52a0fe64b054cb7027592478e1121f85e3a81cb767e9920eeb4578572aa`), as
measured in `docs/native-data/db0-size.md`. SQLite is in the public
domain.

`crates/data/build.rs` compiles it with `fastc_schema.c` into the
compiler only, never into applications, which link the system's
`libsqlite3`. The build has no operating-system layer
(`SQLITE_OS_OTHER`): `fastc_schema.c` registers a file system that opens
nothing, under SQLite's in-memory `memdb`, so the schema database can't
reach a file, the network or a process (ADR 0083 section 7). To update,
replace both files with a newer amalgamation, update this note and the
version in `docs/native-data/db0-size.md`, and rerun the `fastc_data`
tests.
