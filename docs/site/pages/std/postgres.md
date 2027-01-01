A PostgreSQL client. The same `sql { … }` blocks and `one`, `maybe`, `all` and `run` as std.sqlite, on a database whose `fastc.toml` engine is `"postgres"`. `connect` requires verified TLS and SCRAM-SHA-256 sign-in; the URL is a `Secret`.

Building needs libpq's headers. Not yet: `table` records, `rows`, `query` and migrations. See [Databases](../guides/databases.html#postgresql).
