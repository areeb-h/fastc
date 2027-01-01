UUIDs of every RFC 9562 version, held by value as 16 bytes. `v7()` makes keys that sort by creation time, the right default for database rows; `parse` reads text from outside and fails with a `UuidError` saying what is wrong.

A `Uuid` prints, logs and encodes to JSON as canonical text, works as a map key, and binds to SQL with `$id`.
