# ADR 0132: `mut` at the call

- **Status:** Proposed 2026-12-26. Nothing here is implemented; the owner
  decides. It breaks programs, so it is done before 1.0 or not at all.
- **Would revise:** ADR 0073, where it says "There is no mark at the
  call".

## The problem

```fastc
save(account)
check(account)
close(account)
```

One of these changes `account`. Nothing here says which: the reader has to
open three functions. Values make this rarer in Fastc than elsewhere, as a
call can change only a `mut` variable given to a `mut` parameter. They also
make it more surprising when it does happen.

The [principles](../principles.md) say: "Mutation, failure, approximation,
authority and observable effects are explicit". Failure is, by `?` and
`catch` at the call. Mutation is explicit in the declaration only.

## Proposal

```fastc
save(account)
check(account)
close(mut account)
```

- An argument for a `mut` parameter is written `mut name`. Without it, the
  call is refused: "`close` changes `account`; write `mut account`".
- `mut` where the parameter doesn't change its argument is refused too, so
  the word is always true.
- What may be passed doesn't change: a `mut` variable by name (ADR 0073).
- A named argument is `close(account: mut a)`. C functions are the same:
  `read(fd, mut buffer)`.
- It is the word of the declaration, not a new sign such as `&` or `!`.
- **The value before the dot isn't marked:** `xs.push(1)` and
  `parser.advance()` stay as they are.

## What it costs

Counted by pattern matching in this repository; the counts are
approximate.

| Code | Functions with a `mut` parameter | Calls that would need the word |
| --- | --- | --- |
| Compiler ports | 395 of 907 | about 3,700 of 10,200 |
| std | 20 of 953 | about 28 |
| Examples | 1 of 194 | about 6 |

So ordinary programs would hardly notice it, as cost or as help. Code that
passes one changing state through every function would write `mut b` on a
third of its calls.

## For and against

| For | Against |
| --- | --- |
| The reader sees every variable a call may change, without opening it | 3,700 more words in the ports, where `b` is always the state and the word says little |
| It keeps a promise the principles make | The value before a dot stays unmarked, so `p.add(1)` still doesn't tell |
| Changing a parameter to `mut` makes every caller look again | Every existing program with such a call must change |
| Reviews of code written by agents get easier | An editor could show it without changing the language |

The second point against is the strongest. `p.advance()` and
`advance(mut p)` are the same call, and only one would be marked. Marking
the first (`mut p.advance()`) reads badly, and would have to include
`xs.push(1)`, which nobody misreads. The reasoning for the exception: a
method is read as acting on what is before the dot, and an argument is
read as being used.

## Recommendation

Do it, before 1.0. The cost falls on code that `fastc fmt` can rewrite,
and the benefit on everyone who reads a call later. If the exception for
the dot seems too large a hole, the alternative is to leave the language
alone and have editors and `fastc explain` show changing arguments; a
half-way form, where the mark is optional, is worse than both, since its
absence would mean nothing.

## How it would change over

1. One release accepts both. `fastc check` says where the word is missing,
   and a command adds it: only the checker knows which calls need it, so
   it can't be plain formatting.
2. The next release refuses calls without it.
3. The ports change with the Rust compiler, in the same batch.

## Settled by review

- The value before the dot stays unmarked. The reading test checks that
  people understand the difference; if they don't, this ADR is reopened.
- The ports are not rewritten into method calls to avoid the word. That
  would keep the letter of the rule and lose its purpose.
