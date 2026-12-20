An embedded SQLite database, with queries checked against your schema when compiling. Open a file (or `":memory:"`), apply the migrations from `fastc.toml` with `migrate`, and read rows straight into records with `one`, `maybe`, `all` and `rows`.

Transactions are written as `transaction db as tx { … }` blocks; `claim` makes an action run only once per key. See [Databases](../guides/databases.html).
