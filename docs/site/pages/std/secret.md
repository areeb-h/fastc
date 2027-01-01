`Secret[T]` holds a password, token or key so it can't leak by accident: it prints as `Secret(…)`, can't be logged, encoded to JSON or compared with `==`, and is read only with `.reveal()`, which a reviewer can search for. Failing `assert` comparisons that touch a `Secret[T]` (including through `.reveal()`) redact the secret side instead of printing its value.

In native builds, the compiler and runtime zeroize `Secret[T]` stack slots, parameters, temporaries, closures, resumable task frames and tracked heap allocations across normal drop, early return, error propagation (`?`/`fail`/`catch`), buffer resizing, copy-on-write cloning, slicing, `region` exit and task cancellation via an un-eliminable `fc_wipe` barrier. Debug builds (`--debug`) also assert that zero tracked secret allocations remain live at exit.

- Immutable string literals (`Secret(value: "literal")`) live in read-only program memory and cannot be erased at runtime; load real secrets from `std.process.env_secret`, `std.crypto.random_bytes`, files or network.
- Browser/WASM builds wipe linear memory with volatile byte stores, which cannot clear WebAssembly value stack slots or host JS copies; avoid handling long-lived secrets in client views.

std.process's `env_secret` and std.http's `Bearer` give secrets; compare two with std.crypto's `same`.
