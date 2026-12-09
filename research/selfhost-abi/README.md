# Experimental scalar export boundary

Build against the existing selfhost-scanner generated C, using its runtime
initialization and shutdown conventions. This is a separate adapter, not
linked into the compiler. Version 1 exports a keyword classifier using
caller-owned ASCII bytes and an aligned int64 output. Output is unchanged
on returned validation errors. Foreign pointer validity, non-overlap and
runtime lifecycle are trusted caller obligations. No concurrency, callbacks,
unwinding, or recoverable allocation failure is promised. Internal string
allocation is intentional for the canonical baseline; measure it including
conversion before attempting a borrowed view. Do not export FcStr or FcArr.

Next borrowing experiment: prove that a read-only argument cannot escape,
be mutated, be retained by an unknown call, or survive its caller. Preserve
canonical ownership on uncertainty, including failure edges. A scoped
foreign buffer view needs separate validation of layout, UTF-8 and lifetime;
do not treat a raw pointer as an owned runtime string.

Deferred checks: C and Rust callers, empty input, every keyword, non-ASCII,
4096/4097 limits, null arguments, unchanged output on error, leak tracker,
ASan/UBSan, and matched end-to-end benchmarks. No tests run.
