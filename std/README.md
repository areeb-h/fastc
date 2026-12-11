# Standard library sources

Modules shipped inside the compiler ([ADR 0043](../docs/adr/0043-std-modules.md)).
`import std.net` loads `net.fc` from here, embedded in the compiler at build
time and listed in `STD_SOURCES` (`crates/syntax/src/std_library.rs`). Each
module is added with its own ADR. None ships yet: `std.net` (ADR 0044) and
`std.sqlite` (ADR 0045) come next, with the C shims ADR 0042 section 8
allows.
