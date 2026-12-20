What the program was started with: its arguments, its environment variables, and command-line options read straight into a record with defaults.

- `options[T]()` turns `--port 9000 --verbose` into a typed record and answers `--help` with usage text made from it; [Command-line tools](../guides/cli.html) shows the whole pattern.
- `env(name)` gives `str?`; `env_secret(name)` gives a `Secret[str]?` for keys and passwords.
- `args()` is the raw argument list, for the rare program that wants it.
