What every database engine shares. A `sql { … }` block is an `Sql` value with its `$name` values bound; std.sqlite and std.postgres run it, and both fail with the same `SqlError`, so error handling doesn't change with the engine.

- `retryable(e)` says whether running a transaction again may succeed.
- `trusted(text, reason)` is the one way to run SQL text built at run time; `contains` makes a safe `LIKE` pattern.
