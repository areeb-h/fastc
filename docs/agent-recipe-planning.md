# Agent recipe planning

Not a recipe catalog: what a recipe for a future capability must show
before it is added to `fastc agent recipes` (docs/agent-recipes.md). Moved
here from that catalog so agents reading it see only working recipes.

Future recipe admission checklist (not executable examples):

| Capability | Required implementation | Required negative tests |
|---|---|---|
| Borrowed parameters | S2 / O2 | escape, invalidation, returned alias |
| Explicit layouts and endian access | S3 | padding, alignment, overflow, bounds |
| Read-only mapped files | S4 | empty file, bounds, mapping lifetime |
| Regions | S5 / O5 | escape via return, capture, failure cleanup |
| Generational pools | S6 | stale handle, reuse, exhaustion |
| Linear heap blocks | S7 / O6 | double free, leak, use after free |
| Resource contracts | S8 | hidden allocation, opaque foreign call |
| Unsafe boundary | S9 | capability admission, effect propagation |

Do not emit illustrative ADR syntax as compilable code. Add runnable recipes
and rejection fixtures in the same change that implements each capability.

## Coverage inventory

Track recipes for scalar arithmetic and conversions, control flow, records,
sum types, errors, generics, interfaces, collections, strings, byte encoding,
parsing, modules, packages, testing, CLI, file and network I/O, SQLite,
HTTP, authentication, authorization, JSON, logging, C interop, memory,
concurrency, numerical kernels and distributed infrastructure. For each
domain record implemented versus planned, exact source paths, required
capabilities, expected outputs and failure tests. Future features stay
unavailable until compiler-backed discovery and validation agree.
