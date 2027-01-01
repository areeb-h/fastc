Read all of standard input, with a limit. `read_stdin_text(max)` reads to the end and fails rather than truncating when the input is larger than `max` bytes (at most 1 MiB), so a program piped a huge file stops with an error instead of running out of memory.

It blocks until the input ends and expects to be the only reader. For a whole file, std.fs's `read_text` is simpler.
