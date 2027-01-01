---
title: str
description: Methods on str, Fastc's UTF-8 string type.
status: string_views, unicode_case
---
A `str` is UTF-8 text. `s.count()` counts characters and `s.byte_count()` bytes; slices `s[a..b]` take byte offsets and panic inside a character. Strings are values: methods return new strings, except `push`, which appends to a `mut` one. See [Strings and bytes](../language/strings.html).

@example strings/basics.fc run
