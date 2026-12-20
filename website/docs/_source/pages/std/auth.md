The pieces of signing people in: password hashes, signed values and random tokens, built on std.crypto.

- `hash_password` and `verify_password` use Argon2id; store the string `hash_password` gives.
- `sign` and `unsign` protect a value (a session id, a reset link) for one purpose and a limited time.
- `token` makes a random base64url token.

See [Authentication](../guides/auth.html).
