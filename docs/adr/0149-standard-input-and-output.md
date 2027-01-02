# ADR 0149: Reading standard input in pieces, and writing without a newline

- **Status:** Accepted 2027-01-02 by the owner, with the recommended answer
  to the question at the end. Nothing here is implemented; nothing is
  built before 0.4.0 is on `main`.
- **Builds on:** ADR 0081 (when printed lines are written), ADR 0074 and
  ADR 0094 (std.fs's errors), ADR 0112 section 3 (what the commands need).
- **Is also** the ADR std.io never had (ADR 0070 noted it): section 3
  writes down what it does today.

## Context

std.io reads standard input to its end, at most 1 MiB. That fails two
commands:

- `fastc lsp` talks with an editor through standard input and output for as
  long as the editor runs. A message is a header that ends in an empty
  line, then as many bytes as the header says, up to 16 MiB. The program
  must answer before the input ends.
- `fastc check-buffer` reads one source, of up to 8 MiB.

A program that asks a question and reads the answer, or filters lines of a
log, meets the same wall. And `print` always ends its line, while an LSP
message must not have one added.

## 1. Reading

```fastc
export type InputError =
    InputInvalidLimit | InputTooLarge | InputInvalidUtf8
    | InputEnded | InputFailed(code: int)

export fn read_line(max: int = 65536) -> str? fails InputError
export fn read_until(end: str, max: int) -> [byte]? fails InputError
export fn read_exactly(count: int) -> [byte] fails InputError
```

```fastc
fn main() fails {
    while true {
        line = io.read_line()? catch break
        print(line.upper())
    }
}
```

- **The end of input is `none`**, an expected answer and not an error.
- **`read_line`** gives the next line without its `\n` or `\r\n`. An empty
  line is `""`. A last line without an end is a line.
- **`read_until`** gives the bytes up to and with `end`, for formats whose
  line ends must be exact. `read_until("\r\n\r\n", 8192)` is an LSP
  header.
- **`read_exactly`** waits for that many bytes. Memory grows as they
  arrive, so a header that claims 60 MB and sends nothing costs nothing.
- **Cut off is an error.** Input that ends inside what `read_until` or
  `read_exactly` was reading is `InputEnded`.
- **Every read has a limit.** Longer is `InputTooLarge`, never a cut
  result. A limit or count is at most 64 MiB; outside that, and for an
  empty `end`, it is `InputInvalidLimit`.
- **An error that leaves the input in the middle of something stays.**
  After `InputTooLarge`, `InputEnded` or `InputFailed`, every later read
  fails with the same error. Otherwise the rest of a refused message would
  be read as the next one, which whoever sent it could make use of. (Added
  2027-01-02 after a security review; it was advice before.)
- **A failed read is `InputFailed`** with the system's number.
- **They wait.** What was printed is written first (ADR 0081), so a prompt
  is seen before its answer is read. A function doesn't suspend here
  (ADR 0107).

Not offered: reading a single byte, knowing whether input is waiting, other
open files. Nothing needs them.

## 2. Writing

```fastc
export fn write(text: str)
```

```fastc
io.write("Content-Length: {body.byte_count()}\r\n\r\n{body}")
```

`write` is `print` without the newline. It keeps ADR 0081's rules: its
place among printed lines, written before the program waits, at the latest
10 ms of running time later. So there is still nothing to flush, and
`fastc lsp`'s answer leaves before it reads the next message.

- On a terminal it is written at once, so `io.write("Name: ")` is a prompt.
- ADR 0081 promises that a write never holds part of a line. Text from
  `write` has no end of line to wait for, so what it leaves open may be
  written as it is. Whole lines from `print` keep the promise.
- It isn't a second `print`: one text, no list of values.

Bytes that aren't text go out with `fs.write("/dev/stdout", data)`, as
today.

## 3. What std.io does today, and what changes

`read_stdin(max)` reads to the end and `read_stdin_text(max)` also checks
UTF-8. Both stay. Two things change:

- `max` may be up to 64 MiB, where it was 1 MiB.
- A read that fails is `InputFailed`. Today it looks like the end of input.

All reads share one buffer, so they can follow each other. Input held there
isn't seen by others: a child that `process.run_shown` starts, a program
that `process.become` turns into (ADR 0148), or `fs.read("/dev/stdin")`.
Read nothing first if another is to read it.

`InputEnded` and `InputFailed` break a `match` on `InputError` that lists
every case. std.io is experimental, so a changelog line is enough.

## How it is built

- A shim `std/io.c` in place of the `getchar` declaration: one byte, and
  many at once; an interrupted read is taken up again.
- `write` is one new function in `runtime/src/out.c`, beside `print`'s.
  The browser build adds the text to what it collects.
- `runtime/` and `std/*.c` are section 8 paths of the
  [security guidelines](../security-guidelines.md): an independent review
  before `main`. Its questions: does any input make a read take more than
  its limit or hang after its end, and can `write` and the 10 ms timer
  lose, repeat or reorder output?
- Tests: each error by name; a limit met exactly and passed by one; an
  `end` split over two arrivals, and one that starts like itself
  (`aab` in `aaab`); order among `print`, `write` and `eprint` on a file,
  a pipe and a terminal; the framing below against the Rust one's cases.
- Guide, `fastc docs`, and a recipe: a filter that reads lines.

## Difference from the Rust command

When the editor is gone, the Rust `fastc lsp` ends with status 1 and a
message. A Fastc program that writes to a closed pipe is ended by SIGPIPE,
as `print` does. An editor that is gone sees neither.

## Evidence so far (2027-01-02)

A prototype of section 1, as a module with its own C shim, in a release
build on Linux. `write` was a stand-in that wrote at once: the buffered one
isn't tried.

- The framing of `crates/cli/src/protocol_frame.rs`, written on these
  functions in 30 lines, sent back two messages with text outside ASCII and
  one of 16 MB (0.09 s, both ways), and answered three messages one at a
  time through open pipes.
- It refused a body cut off, a header cut off, a bare `\n`, a missing, a
  repeated, a signed and an overflowing length, a header over 8 KiB and a
  body that isn't UTF-8. It hasn't been run beside the Rust one.
- `read_line` read `\n`, `\r\n`, empty lines, a last line without an end
  and no input at all, and refused text that isn't UTF-8 and a line over
  its limit.

## Decided by the owner (2027-01-02)

As recommended:

**`io.write(text)`** (recommended), or `print(text, end: "")` as in Python.
The second adds an option to a builtin that takes any number of values, for
something few programs do.
