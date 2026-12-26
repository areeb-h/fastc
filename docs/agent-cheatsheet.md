# Fastc 1-Page Agent Cheat Sheet

Read this first. Do NOT guess Python, Rust, Go or TypeScript syntax.
Run the compiler after every edit — its `--json-v1` diagnostics tell you the exact fix.

## 1. Mandatory 5-step loop

```sh
fastc agent recipe NAME > app.fc   # start from a verified scaffold (see table below)
fastc check app.fc --json-v1       # fix every diagnostic until "status": "ok" (exit 0)
fastc fmt app.fc                   # format
fastc test app.fc                  # run unit + property tests (exit 0)
fastc run app.fc                   # verify output (or `fastc build app.fc -o app`)
```

Never invent a method or module name. Discover in one call:
- `fastc capabilities --json` — every feature & std module with its level (`supported` = Preview, `experimental`, `in_progress`, `not_available`)
- `fastc docs std.MODULE --json` — exact signatures & docs for any std module
- `fastc docs "[int]" --json` (or `str`, `decimal`, `map`, `array`) — exact built-in methods
- `fastc agent topic NAME` — deep dive (`start`, `syntax`, `tests`, `mistakes`, `logging`, `par`)

## 2. Do NOT write → Write instead

| Wrong (other languages) | Right (Fastc) |
|---|---|
| `// comment` | `# comment` (`//` is integer division!) |
| `let x = 1` / `var x = 1` / `let mut x = 1` | `x = 1` (immutable) or `mut x = 1` (mutable) |
| `struct User { name: str }` | `type User(name: str)` |
| `enum Color { Red, Blue }` | `type Color = Red \| Blue` |
| `func f()` / `def f():` | `fn f(x: int) -> int { … }` |
| `&&` / `\|\|` / `!x` | `and` / `or` / `not x` |
| `null` / `nil` / `None` / `x ?? 0` | `none` (in `T?`) and `x catch 0` |
| `if x != none { use(x) }` | `if let v = x { use(v) }` or `x catch fallback`; `x == none` only asks, it unwraps nothing |
| `xs.len()` / `s.length` / `xs.size()` | `xs.count()` / `s.count()` |
| `x -> x + 1` | `x => x + 1` (or `it + 1` in `.map(it + 1)`) |
| `elif cond` / `switch x` | `else if cond` / `match x { 1 => … }` |
| `try { f() } catch e { … }` | `f() catch e { … }` or `f() catch fallback` |
| `catch e => { stmt; val }` | `catch e { stmt` (newline) `val }` (no `=>` before block) |
| `catch e { ErrA => 1 }` | `catch e => match e { ErrA => 1 }` |
| `import std.secret.Secret` | `import std.secret.{Secret}` (braces for symbols!) |
| `7 / 2` expecting int | `7 // 2` is `3` (`7 / 2` is float `3.5`) |
| `println("hi")` | `print("hi")` (stdout) or `eprint("err")` (stderr) |
| `x = a + b` across lines before `+` | put `+` at end of line, or wrap in `(…)` |
| JSON text `"{{\"a\": 1}}"` | raw string `"""{"a": 1}"""` (no escapes, no `{…}`) |
| `Secret` in `print`/`log`/`==` | `s.reveal()` only where needed; `crypto.same(a.reveal(), b.reveal())` |

## 3. Complete mini-system (records, errors, decimals, secrets, tests)

```fastc
import std.secret.{Secret}
import std.crypto

type PayError = Unauthorized | NonPositive

fn charge(token: Secret[str], expected: Secret[str], net: decimal[18, 2]) -> decimal[18, 2]
    fails PayError {
    if not crypto.same(token.reveal(), expected.reveal()) { fail Unauthorized }
    if net <= 0.00d { fail NonPositive }
    tax = (net * 0.075d).round(scale: 2, mode: HalfEven)
    (net + tax).fit(18, 2)
}

test "charge adds rounded tax" {
    key = Secret("tok_demo")
    got = charge(key, key, 100.00d) catch _ => 0.00d
    assert got == 107.50d
    assert charge(Secret("bad"), key, 100.00d) fails Unauthorized
}

test "positive amounts stay positive" (amt: decimal[18, 2]) {
    if amt > 0.00d and amt < 1000000.00d {
        key = Secret("tok_demo")
        got = charge(key, key, amt) catch _ => 0.00d
        assert got >= amt
    }
}
```

## 4. Pick a verified recipe instead of writing boilerplate

Run `fastc agent recipe NAME > app.fc` to start from a compiling, tested program:

| Need | Recipe (`fastc agent recipe NAME`) |
|---|---|
| HTTP API + SQLite + tests | `library_api`, `route_tests`, `typed_routes` |
| Auth, passwords, signed tokens, secrets | `credentials`, `authorization` |
| Money, decimals, invoices, banking ledger | `invoice`, `secure_ledger`, `transfer`, `reconciliation` |
| CLI tool with `--flags` + `--help` | `cli_options` |
| JSON encoding, decoding, API field views | `json_roundtrip`, `api_views` |
| UUIDs, timestamps, monotonic timers | `uuid_keys`, `timing` |
| Parallel data processing (`std.par`) | `parallel_stats` |
| Low-level bytes, slices, in-place sorting | `byte_buffer`, `byte_scanner`, `bucket_counts` |
