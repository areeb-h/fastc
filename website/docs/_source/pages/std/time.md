Clocks, durations and timestamps. Three types are kept apart on purpose: a `Time` is a point on the wall clock (store it, send it, compare it across machines); an `Instant` is a monotonic reading for measuring; a `Duration` is a span between two of either.

- `now()`, `.rfc3339()` and `parse` for timestamps; `monotonic()` and `elapsed` for measuring.
- `seconds(n)`, `milliseconds(n)` and the others make durations; `sleep` waits.
- Only UTC: there are no other time zones.
