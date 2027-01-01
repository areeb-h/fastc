---
title: Authentication
description: Password hashing with Argon2id, signed values for sessions and links, random tokens, and route guards that make an authenticated state.
status: std:auth, std:crypto, std:secret, guards
---
:::warning Experimental
std.auth, std.crypto and guards are experimental.
:::

## Passwords

`hash_password(password)` hashes with Argon2id and a random salt, giving a PHC string that carries its parameters: store that. `verify_password(password, hash)` checks one, and `needs_rehash(hash)` says when to hash it again after a successful login.

@example std/auth.fc run

`verify_password` is false for a hash that is over 256 bytes or asks for more than verifying is allowed (64 MiB, 8 passes, 8 lanes), so a stored or supplied hash can't make a login exhaust a server's memory.

## Signed values

`sign(key, value, purpose, lasts)` signs `value` for a purpose (`"session"`, `"reset"`, `"verify-email"`) and a number of seconds (saturating at the 64-bit timestamp bounds). `unsign(key, signed, purpose)` gives the value back, or `none` when it was changed, signed with another key or for another purpose, or has expired. Give `unsign` a list of keys, newest first, to rotate keys without signing everyone out.

Keys are `Secret[[byte]]`: `new_key()` makes one, `key_text(key)` writes it as text to store, and `key_of(text)` reads it back (from the environment or a secrets store), failing with `KeyError` for one under 32 bytes while still wiping the decoded buffer. Derived subkeys in `std.auth` and `std.action` are also wrapped in `Secret[[byte]]`, so the compiler and runtime zeroize key material on drop, resize, error unwinding and task cancellation (see [`std.secret`](../std/secret.html)).

`token(bytes)` is a random base64url token: a session id, a reset link, an idempotency key.

## Guards

A route's state can be made by a guard: a function checked like a handler, which takes the request's parts it needs (here `Bearer`) and gives the state its routes take, or fails with `AuthError`. `routes.through(guard)` puts a list of routes behind it.

@example guides/guards.fc run

The guarded state type is `sealed`, so only the guard can make it: a handler that takes a `Viewer` can't be reached without signing in. More on route tables in [HTTP services](http.html).

## Hashes and comparisons

std.crypto has SHA-256, HMAC-SHA-256, BLAKE2b, Argon2id, random bytes, hex, and `same(a, b)`, a comparison that takes the same time wherever its inputs differ.

@example std/crypto.fc run
