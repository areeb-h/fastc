# Reading test for ADR 0131 and ADR 0132

Not run yet. For at least five programmers who have never seen Fastc. It
takes about ten minutes, on paper or on a screen.

**How to run it.** Give out part 1 only. Say: "This is a language you
don't know. There are no trick questions. Guess, and say when you are
guessing." Don't explain anything or help. Write down the first answer.
An agent's answers are kept apart and don't count.

A form passes when at most one person in five gets it wrong. If more do,
it is redesigned and tested on other people.

## Part 1: questions

**A.** What happens when `line` is `"a b c"`? And `"a b c d"`?

```fastc
[level, service, ms] = line.words() else return none
```

**B.** What are `command` and `rest` when `args` is `["add", "x", "y"]`?
When it is `["add"]`? When it is `[]`?

```fastc
[command, ...rest] = args else return usage()
```

**C.** For which values of `size` does this print?

```fastc
if size not in 1..=64 {
    print("bad size")
}
```

**D.** What does this print?

```fastc
for i in (0..3).reverse() {
    print(i)
}
```

**E.** `counts` is empty. What does it hold after each line?

```fastc
counts["a", default: 0] += 1
counts["a", default: 0] += 1
```

**F.** `defaults` is `{"port": 80, "host": "x"}`. What is `settings`? Has
`defaults` changed?

```fastc
settings = {...defaults, "port": 8080}
```

**G.** After these lines, which variables may have changed?

```fastc
save(account)
close(mut account, reason)
parser.advance()
```

**H.** What could go wrong on this line, and what happens in each case?

```fastc
[name, port] = read_fields()? else return none
```

Last: which of these did you have to guess, and which would you have
written differently?

## Part 2: answers, for whoever runs it

| | Right answer | The mistake to look for |
| --- | --- | --- |
| A | the three names are set; four words returns `none` | "the fourth is ignored" |
| B | `"add"` and `["x", "y"]`; `"add"` and `[]`; `usage()` is returned | "`["add"]` fails, as there is no rest" |
| C | below 1, or above 64 | leaving out or adding 64 |
| D | 2, 1, 0 | 3, 2, 1 |
| E | `{"a": 1}`, then `{"a": 2}` | "still empty", or "1 both times" |
| F | port 8080, host x; `defaults` hasn't changed | "`defaults` changed", or two ports |
| G | `account`, at the second call only; `parser` may have, as a method can change what is before its dot | "`reason` too"; "`parser` can't have, there is no `mut`" |
| H | reading fails: the error goes to the caller; not two fields: `none` is returned | one answer for both |

## Results

None yet.
