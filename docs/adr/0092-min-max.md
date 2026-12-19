# ADR 0092: `a.min(b)` and `a.max(b)` on numbers

- **Status:** Accepted 2026-12-15; implemented; Preview since 2026-12-18
  (`number_min_max`, ADR 0070 batch 3; exit checks below)
- **Date:** 2026-12-15
- **Builds on:** ADR 0071 (self-hosting), ADR 0091 (SH3, the self-hosted
  diagnostics renderer, which found the gap)

## Context

Fastc had no minimum or maximum. Every program that clamps a value
wrote its own `fn min(a: int, b: int) -> int`. The self-hosted parser
carried two such helpers and called them 39 times; porting the
diagnostics renderer needed them again, for clamping a byte offset into
a file and for the edit-distance recurrence. The owner's direction is to
close gaps like this in the language, not around them.

## Decision

`int`, the sized integer types (`byte`, `i32` and the others) and `float`
have `a.min(b)` and `a.max(b)`. The argument is converted to the
receiver's type as any argument is, and the result has that type.

```
print(3.min(7), 3.max(7))            # 3 7
pos = at.max(0).min(n)               # clamp into 0..=n
print(2.5.min(1.0))                  # 1.0
```

- **Methods, not free functions.** They read left to right and chain
  (`a.max(lo).min(hi)` clamps), like `abs`, `to` and `wrap`. A call to
  `min(a, b)` is refused with the hint "`min` is a method: `a.min(b)`".
- **Each side is evaluated once,** receiver first.
- **Ties give the receiver.** `a.min(b)` is `b` only when `b < a`.
- **NaN panics.** Like `<`, an ordering comparison with NaN panics with
  "ordering comparison with NaN"; there is no silent IEEE `fmin`.
- **One argument, of a number type.** `x.max()` is refused with
  "`.max()` takes the other value"; `str`, `bool` and other types have
  no `min` or `max`.

## Consequences

- The local helpers leave `compiler/syntax/parser.fc`; the self-hosted
  parser keeps exact parity with the Rust one.
- A free `min`/`max` over arrays (`xs.min()`) is a separate question,
  not decided here.
- Implementation: `Builtin::Min`/`Builtin::Max` in the checker
  (`call.rs`, `hir.rs`), the same may-fail effect as `<` (`effects.rs`),
  a conditional over the shared `compare` in `emit_c`, and signatures in
  `fastc docs int --json --signatures`.

## Validation

- `tests/golden/min_max.fc`: ints, sized integers, floats, ties,
  chained clamping, negative values; clean under `--debug`.
- `tests/golden/err_min_max.fc`: free-function call, a missing
  argument, a float argument to an int receiver, `str` and `bool`.
- `tests/golden/panic_min_nan.fc`: NaN panics with exit code 101.

## Exit checks (ADR 0070 batch 3, 2026-12-18)

This ADR had no exit-check section. Written from its decision and
Validation section, each is met:

- Ints, sized integers, floats, chained clamping, negative values,
  `i64`'s largest value (`tests/golden/min_max.fc`, debug and release).
- **Ties give the receiver:** `x.min(x)`, and signed zero, where it can
  be seen: `0.0.min(-0.0)` is `0.0` and `(-0.0).min(0.0)` is `-0.0`
  (`min_max.fc`).
- **Each side once, receiver first** (`min_max.fc`'s `noisy`, and
  `tests/golden/evaluation_order.fc`).
- **NaN panics** with exit 101 (`tests/golden/panic_min_nan.fc`).
- **Refusals:** a free-function call, a missing argument, a float
  argument to an int receiver, `str` and `bool`
  (`tests/golden/err_min_max.fc`).
- No formatter test: a method call has no syntax of its own.
