# Standard library sources

Modules shipped inside the compiler ([ADR 0043](../docs/adr/0043-std-modules.md)).
`import std.net` loads `net.fc` from here, embedded in the compiler at build
time and listed in `STD_SOURCES` (`crates/syntax/src/std_library.rs`). Each
module is added with its own ADR, and its C shim, if any, sits beside it
(`sqlite.c`) and is listed in `STD_SHIMS`.

| Module | ADR | Status |
|---|---|---|
| `std.sqlite` | [0045](../docs/adr/0045-std-sqlite.md) | experimental |
| `std.net` | [0044](../docs/adr/0044-std-net.md) | experimental; tested on Linux only |
