`Secret[T]` holds a password, token or key so it can't leak by accident: it prints as `Secret(…)`, can't be logged, encoded to JSON or compared with `==`, and is read only with `.reveal()`, which a reviewer can search for.

std.process's `env_secret` and std.http's `Bearer` give secrets; compare two with std.crypto's `same`.
