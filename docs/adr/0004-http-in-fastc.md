# ADR 0004: The HTTP layer is written in fastc

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Phase 6 of `docs/roadmap.md` needs an HTTP/1.1 parser and server. The
runtime is libc only (design §13), and the compiler binary holds no
libraries (design §14).

## Decision

`std.http` is fastc source shipped with the compiler, built on `std.net`
(sockets and `epoll` through `extern`). The parser is fastc code, fuzzed
with a never-crash oracle.

## Rejected alternatives

- **A vendored C parser.** Reaches phase 6 sooner, but adds C the runtime
  doesn't own, and leaves fastc's own strings and bytes untested on the
  workload they exist for.

## Consequences

- The parser exercises phases 1–4 end to end; its speed is a direct
  measurement of fastc's string handling.
- Phase 6 waits for strings, maps, modules and `extern` to be finished.
