---
title: How secure is Z27?
description: What Z27 protects you from, what it doesn't, who has checked it, and what it shouldn't be used for yet.
---
**Short answer: safer by design than C, tested hard, and not yet proven enough to trust with anything important.** Don't put people's data, money or a public service on it yet.

## What it protects you from

In code written in Z27, the compiler refuses these mistakes, or the program stops with a message before harm is done:

- **Memory faults:** reading or writing outside a value, using freed memory, freeing twice.
- **Silent wrong numbers:** overflow and division by zero stop the program instead of giving a wrong answer.
- **Forgotten errors:** a function that can fail says so in its type, and the compiler won't let you ignore it.
- **SQL injection:** values in a `sql { }` block are always sent separately from the text.
- **Leaked secrets:** a `Secret` isn't printed or logged unless you write `.reveal()`.
- **Data races:** functions run side by side can't change shared values.

## What it doesn't protect you from

- **Wrong logic.** A program can be safe and still do the wrong thing. That's what tests are for.
- **C code you call.** `extern` functions run without any of these checks.
- **Being overwhelmed.** The web server has limits on what it reads and holds, but memory and time aren't bounded by the language.
- **Bugs in Z27 itself.** The compiler's reasoning is tested, not mathematically proved, and it trusts GCC or Clang, the C library and Linux.

## Who has checked it

Nobody outside the project. **There has been no audit by an independent security firm.** The security reviews so far were done by AI agents that hadn't written the code under review. They found real faults:

- The December 2026 audit found 12 problems, all fixed in 0.2.13.
- **0.3.2, 0.3.3 and 0.3.4 fixed security faults too.** If you have an older version, update. The [release notes](releases/index.html) say what changed.

Expect more to be found. A young compiler has faults nobody has met yet, and fixes go into the newest version only.

What runs on every change: hundreds of programs whose output is compared, memory-error detectors on the runtime and the compiled programs, tests that each safety check really stops the program, and a comparison of compiler parts written twice. The compiler uses no outside Rust packages.

## Next to Go and Rust

| | Z27 | Go | Rust |
|---|---|---|---|
| Memory safety | Checked by the compiler and while running | Garbage collector and checks while running | Checked by the compiler and while running |
| Data races | Refused | Possible; there's a detector | Refused in safe code |
| Integer overflow | Stops the program | Wraps around | Wraps around in release builds, unless turned on |
| Used in production for | Not yet | More than ten years | More than ten years |
| Outside review | None | Extensive | Extensive |

The last two rows matter most. For something important today, use Go or Rust.

## If you try it

- Use the newest version, and check the download: `FASTC_VERIFY=attestation` proves it was built by the project's own workflow.
- Put a proxy with HTTPS and request limits in front of a server, and run it [locked down](../guides/docker.html#run-it-locked-down).
- Keep backups, and keep real personal data out.

Found a fault? Please [report it privately](https://github.com/areeb-h/fastc/security/advisories/new), not in a public issue. The full list of promises, and what they rest on, is in the [threat model](https://github.com/areeb-h/fastc/blob/main/docs/threat-model.md).
