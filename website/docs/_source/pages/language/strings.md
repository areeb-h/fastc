---
title: Strings and bytes
description: Interpolation, raw strings, string methods, slicing, UTF-8 bytes and byte literals.
status: raw_strings, byte_literals, string_views, unicode_case
---
A `str` is UTF-8 text. Strings are values: methods return new strings, and `s.push(t)` appends to a `mut` one.

## Literals and interpolation

@example strings/basics.fc run

- `"…{expr}…"` interpolates any value that can be printed. Write `{{` and `}}` for literal braces.
- Escapes: `\n`, `\t`, `\r`, `\0`, `\\`, `\"` and `\u{…}`, 1 to 6 hex digits naming a Unicode character (`"\u{e9}"` is `é`).
- A bidirectional control character (U+202A to U+202E, U+2066 to U+2069, U+200E, U+200F, U+061C) is refused anywhere in source, in strings and comments too: it can make code display in an order other than the one it compiles in. Write it as an escape, `"\u{202E}"`.
- A **raw string** `"""…"""` (Preview) has no escapes and no `{…}` holes, so JSON, regular expressions and paths are written as they are. It may span lines, keeping their breaks and indentation; the first `"""` closes it, so it can't contain `"""` or end with `"`.

### Formatting a hole {#formatting}

A hole may end with a format, `{value:spec}`, where the spec is `[<>^ or 0][width][.precision]`: `<`, `>` or `^` aligns left, right or centred in `width` characters, `0` fills a number's `width` with zeros after its sign (`{-42:06}` is `-00042`), and `.precision` sets a float's digits after the point; each is at most 65535. Numbers align right and everything else left unless the spec says otherwise; `0` on anything but a number is an error.

@example strings/format.fc run

## Methods

The full list, with signatures, is on [str](../builtins/str.html). The ones you'll reach for:

| Method | Gives |
|---|---|
| `s.count()` | the number of characters (`s.byte_count()` for UTF-8 bytes) |
| `s.trim()`, `trim_start()`, `trim_end()` | without surrounding whitespace |
| `s.split(sep)`, `s.words()`, `s.lines()`, `s.chars()` | `[str]` |
| `s.split_once(sep)` | `(str, str)?`: the text before and after the first `sep` |
| `s.contains(t)`, `starts_with`, `ends_with` | `bool` |
| `s.find(t)`, `find_last`, `find_from(t, start)` | the byte offset as an `int?`, `none` when absent |
| `s.replace(old, new)`, `s.repeat(n)` | new strings |
| `s.strip_prefix(p)`, `strip_suffix` | without the prefix or suffix |
| `s.to_int()`, `s.to_float()` | an `int?` or `float?`, `none` when the text isn't a number |
| `s.upper()`, `s.lower()` | Unicode case, with no locale |
| `s.ascii_upper()`, `s.ascii_lower()` | ASCII letters only (experimental) |
| `xs.join(sep)` | an array of strings joined |

Arrays, strings and maps have `.count()`, not `.len()`.

### Case

`upper()` and `lower()` follow Unicode, so the byte count can change (`"straße".upper()` is `STRASSE`). Protocol text such as header names uses `ascii_lower()` and `ascii_upper()`, which change ASCII letters only. Don't compare identities (user names, emails, allowlists) with `upper()` or `lower()`: some letters fold into ASCII (`"admın".upper()` is `ADMIN`). Compare exactly, or with `ascii_lower()`.

## Slices

`s[a..b]`, `s[a..]` and `s[..b]` (Preview) slice by byte offset. An offset inside a UTF-8 character panics, as does one out of range; bounds are never negative literals. A slice is a value; one of 64 bytes or more shares its source's storage and keeps all of it alive.

## Bytes

@example strings/bytes.fc run

- `s.bytes()` is the string's UTF-8 as `[byte]`; `s.byte_at(i)` reads one; `data.to_str()` turns bytes back into a string and fails with `InvalidUtf8` when they aren't UTF-8.
- Single quotes make a **byte literal** (Preview): `'a'` is a `byte`. Compare bytes with literals, `s.byte_at(i) == '{'`, and match them, ranges included: `'0'..='9' => …`. Escapes: `\n \t \r \0 \\ \'` and `\xNN`.
- A byte literal holds one ASCII character: `'é'` is two bytes in UTF-8 and refused, as are `''` and `'ab'`. There is no `char` type; `s.chars()` gives the characters as strings.
