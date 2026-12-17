# ADR 0106: std.time, the wall clock, a monotonic clock and durations

- **Status:** Accepted 2026-12-15; implemented, experimental
- **Date:** 2026-12-15
- **Builds on:** ADR 0043 (std modules), ADR 0062 (`sealed`, `opaque`),
  ADR 0042 (C interop), the standard library roadmap's SL7 ("monotonic/wall
  clock distinction")

## Context

A Fastc program can't ask what time it is. std.log stamps events, std.http
writes `Date` headers and measures timeouts, and std.uuid's v7 reads the
clock, each in its own C; a program has none of it. Programs that need a
timestamp, to measure how long something took, or to wait, declare
`clock_gettime` in an `extern` block of their own, with the `struct
timespec` arithmetic and overflow that come with it, and mix the two clocks:
measuring a duration with the wall clock gives a wrong or negative answer
whenever the clock is set (NTP corrections, a laptop waking, an operator).

Every language with a standard clock API ended up separating them: Rust's
`SystemTime` and `Instant`, Go's monotonic reading inside `time.Time`,
Java's `Instant` and `System.nanoTime`, Python's `time.time` and
`time.monotonic`. Where they are one type (Go before 1.9, JavaScript's
`Date.now()` for timing) durations go wrong when the clock moves.

## Decision

A std module, `std.time`, experimental, with three types and no compiler
change: everything is ordinary Fastc over a shim of three C functions.

### Types

```
export type Duration(nanos: int)
export type Time(unix_nanos: int)
export type Instant(nanos: int) sealed opaque
export type DateTime(year: int, month: int, day: int, hour: int = 0, minute: int = 0, second: int = 0, nanosecond: int = 0)
export type Weekday = Monday | Tuesday | Wednesday | Thursday | Friday | Saturday | Sunday
export type TimeError = Format(at: int, message: str) | Range(message: str)
```

- **`Time`** is a point on the wall clock: nanoseconds since
  1970-01-01T00:00:00Z, leap seconds not counted (Unix time). It is plain
  data: compared with `==`, stored, sent as JSON (as `{"unix_nanos": …}`;
  RFC 3339 text is `.rfc3339()`), and moves when the system clock is set.
- **`Instant`** is a reading of the monotonic clock (`CLOCK_MONOTONIC`):
  it never goes back and isn't changed by setting the clock, but its zero
  is unspecified and differs between processes and boots. It is `sealed
  opaque` (ADR 0062), so outside std.time it isn't made by hand, read,
  matched, sent as JSON or logged; the checker says so and names
  `.elapsed()`, `.since()` and `.remaining()` (`tests/golden/err_std_time`).
  An `Instant` stored in a database or sent to another process would be a
  number that looks meaningful and isn't.
- **`Duration`** is a span in nanoseconds, negative when it runs
  backwards; any `int` is one, so it is plain data.

All three hold one 64-bit count of nanoseconds. A `Time` therefore lies
between 1677-09-21T00:12:43.145224192Z and 2262-04-11T23:47:16.854775807Z,
and a `Duration` within about 292 years. That range covers every clock
reading and calendar date an application handles; seconds-and-nanoseconds
pairs would widen it at the cost of two fields in every value and every
operation. Arithmetic past the ends panics, as all integer overflow does
in Fastc. A clock reading outside the range (a system clock set past 2262)
is a panic in the shim, never a wrapped or clamped value.

### Functions

Durations: `nanoseconds(n)`, `microseconds(n)`, `milliseconds(n)`,
`seconds(n)`, `minutes(n)`, `hours(n)`; `d.as_micros()` and `d.as_millis()`
(rounded toward zero), `d.as_seconds() -> float`; `d.plus(e)`, `d.minus(e)`;
`d.text()`: `1h2m3.5s`, `2m0s`, `1.5s`, `250ms`, `1.5µs`, `40ns`, `0s`,
largest unit first, the fraction without trailing zeros (Go's
`Duration.String`).

The monotonic clock: `monotonic() -> Instant`, `elapsed(start) ->
Duration`, `later.since(earlier) -> Duration`, `i.plus(d) -> Instant` for a
deadline, `remaining(deadline) -> Duration` (zero once passed), and
`sleep(d)`, which waits at least `d` (a signal doesn't shorten it) and not
at all when `d` isn't positive. It blocks the process; a std.http worker
serves no one while it sleeps, as the docs say. (Since ADR 0107's slice C2,
a std.http handler that sleeps is parked and its worker serves others;
anywhere else the thread still waits.)

The wall clock: `now() -> Time`; `from_unix_seconds(s)`,
`from_unix_millis(ms)`; `t.unix_seconds()` and `t.unix_millis()`, rounded
toward the past (so 1 ms before 1970 is second -1, as `date` and every Unix
API count); `t.plus(d)`, `t.minus(d)`, `later.since(earlier)`.

Calendar fields in UTC, the proleptic Gregorian calendar: `t.utc() ->
DateTime`, `t.weekday() -> Weekday`, and `from_utc(fields) -> Time fails
TimeError`, which refuses a field out of its range, naming it (month 13,
February 29 in a common year, hour 24, second 60) and a time outside what a
`Time` holds. The conversions are H. Hinnant's `days_from_civil` and
`civil_from_days`, in Fastc; `//` and `%` are Euclidean, as they need.

RFC 3339 (section 5.6, `date-time`):

- `t.rfc3339()` writes UTC with `Z`, and a fraction of 3, 6 or 9 digits
  when `t` isn't a whole second, the fewest that are exact:
  `2026-12-15T18:43:58Z`, `2026-12-15T18:43:58.794Z`. `parse` reads it back
  to the same `Time`.
- `parse(text) -> Time fails TimeError` reads `YYYY-MM-DDTHH:MM:SS`, an
  optional fraction of 1 to 9 digits, then `Z` or `±HH:MM`; `t` and `z` may
  be lowercase, as the RFC allows. It refuses, with the byte offset where
  the text stops matching: a space for `T`, missing seconds, an offset
  without its colon, an offset hour over 23, more than 9 fraction digits
  (a `Time` holds nanoseconds; rounding would read a different time than
  written), anything before or after, and text over 64 bytes. It refuses a
  leap second (`:60`), which Unix time can't represent, rather than moving
  it to the next second. `-00:00` (an unknown local offset) reads as UTC,
  the same instant. The range check applies to the UTC result, so
  `2262-04-12T00:47:16+01:00` is accepted.

### What the shim does

`std/time.c`: `fastc_time_wall` and `fastc_time_monotonic` read
`clock_gettime` and multiply with overflow checks; `fastc_time_sleep` calls
`nanosleep`, resuming with the time left when a signal interrupts it. One
new `extern` block (ADR 0042's count).

## Not decided here

- **Time zones other than UTC and daylight saving time.** Converting to a
  zone needs the IANA database: reading the system's `/usr/share/zoneinfo`
  (absent in minimal containers and differing between machines) or
  shipping one (about 400 KB, updated several times a year). That choice,
  and the API for ambiguous and skipped local times, belong to their own
  ADR, which can add `DateTime` conversions for a zone without changing
  anything here.
- **Formatting other than RFC 3339** (HTTP dates, `strftime`-style
  patterns) and parsing anything more lenient.
- **Calendar arithmetic** (adding months, the last day of a month) beyond
  what `DateTime` and `from_utc` already allow.
- **Database columns.** ADR 0084's table of PostgreSQL types, written
  before this ADR, names std.time types `timestamp` and `datetime` as
  placeholders; the types are `Time` (an instant, like `timestamptz`) and
  `DateTime` (fields, like `timestamp` without a zone). Binding and reading
  them is a later step, which must decide what happens to nanoseconds
  PostgreSQL can't hold (it keeps microseconds) and how SQLite, which has no
  time type, stores them. Until then a `Time` is bound as its `int` or its
  RFC 3339 text.
- **A clock a test controls.** `now()` and `monotonic()` read the real
  clocks; tests build `Time` values with `from_unix_seconds`, `parse` or
  `Time(unix_nanos:)`, and measure with tolerances.

## Evidence

- `tests/golden/std_time.fc`: durations' text, RFC 3339's examples (section
  5.8) both ways, both ends of the range to the nanosecond, every refusal
  with its message, calendar fields, leap days, and the clocks (a 20 ms
  sleep measures at least 20 ms; a deadline's `remaining`; the monotonic
  clock never goes back).
- `crates/cli/tests/time.rs`: 5,012 seeded times over the whole range
  against GNU `date` (text, fields, weekday, Unix seconds, and
  `parse(rfc3339(t)) == t` for each), 2,000 random texts with offsets read
  as `date` reads them, and `now()` between two readings of the system
  clock. Changing the weekday's offset by one day fails it.
- `tests/golden/err_std_time.fc`: an `Instant` read, made by hand, encoded
  as JSON and logged, each refused with the functions to use.
