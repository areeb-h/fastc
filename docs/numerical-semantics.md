# Numerical semantics and optimization admission

Status: proposed NC0 contract; existing accepted ADRs take precedence.
No new public type or behavior is implemented by this document.

## Verified source inventory

- crates/check/src/hir.rs: Ty::Float and seven Fixed integer variants.
- crates/emit_c/src/c.rs: Float lowers to double; direct C arithmetic;
  ordered float comparisons call checked runtime helpers.
- runtime/include/fastc/rt.h: FcArr stores element descriptor, length,
  capacity, data pointer and inline room; reference-counted copy-on-write
  semantics. Since 2026-12-12 an array created with up to 1 KiB of
  elements keeps them in the header's allocation.
- ADR 0009: IEEE division, checked integer division and conversion,
  IEEE equality and panic on ordered NaN comparisons.
- Existing finite arithmetic fixtures passed at 4bced7e. New IEEE fixtures
  at 5742809 await execution validation.

## Proposed strict numerical contract

Preserve float as binary64. Introduce binary32 only after full checker,
emitter, runtime, descriptor, formatting, collection and tooling integration.
Do not silently narrow or mix floating types. Specify conversion spelling
and rounding before exposing a public type. Integer division continues
to follow ADR 0009; resolve binary32 division explicitly before admission.

Default rounding is nearest, ties to even for basic arithmetic and
precision conversion; round() retains its existing ties-away rule.
Preserve signed zero, infinities, NaN classification and gradual underflow.
NaN payload identity is not promised. Preserve existing ordered comparison
panic semantics, including in vectorized code. Explicit numerical APIs
may define different reduction or comparison semantics only with a contract.

No implicit reassociation, reciprocal approximation, contraction or
flush-to-zero. Audit existing native compiler flags and generated code
before claiming this guarantee. Contraction, audited 2026-12-13: builds
had no `-ffp-contract` flag. On `FASTC_TARGET_CPU=x86-64-v3` and `v4`,
`x * x - y` gave 2^-60 for an exact 0 as a scalar, in a vectorized `map`
(every element) and in a running total: under GCC 13.3 in release
builds, and under Clang 18.1 in release and debug builds alike, since
Clang contracts even at `-O0`. Every build now passes
`-ffp-contract=off`. `crates/cli/tests/float_contract.rs` checks the
three forms with `cc` and `clang`, release and debug, on `portable` and
each FMA target the host can run. A fused multiply-add the program asks
for would be its own operation, not a compiler's choice. The other items
stay to audit. Separate reproducibility from mathematical
accuracy: transcendental implementations need documented error bounds,
not an unsupported cross-platform bitwise guarantee. std.math (ADR 0114,
experimental) documents its: exact for `sqrt`, `fma`, `copysign` and
rounding, the C library's for the rest, with no bitwise promise across
machines; the calls are kept from compile-time folding so release and
debug builds agree.

## Optimization admission

Each transformation must preserve observable values, failure behavior,
evaluation order where observable, ownership and alias semantics.
Strict reductions retain specified accumulation order. Independent lanes
may vectorize without changing that order. Fused multiply-add requires
an explicit contract or proof of equivalence. Check shape and byte-size
arithmetic before allocation or pointer arithmetic.

## Remaining NC0 gates

Audit toolchain floating-point flags and target assumptions; verify
subnormal behavior, conversion boundaries, ordered NaN failures, array
layout and aliasing. Add negative controls and cross-compiler parity.
Measure contiguous workloads against native C and available NumPy,
PyTorch and Helix implementations. Record RSS and executable size.
Do not close NC0 or advertise binary32 support until evidence exists.
