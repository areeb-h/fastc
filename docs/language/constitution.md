# Fastc syntax constitution

Accepted direction for development; not a declaration of implemented features.
Subordinate to docs/principles.md and existing accepted ADRs. Changes to
existing semantics require an explicit ADR and migration evidence.

- Explicit intent, implicit mechanics. Types, mutation, failure and authority
  remain visible; ownership, scheduling and specialization are compiler work.
- One canonical spelling per concept. Keep fn, type, mut, ->, !, ?, catch,
  match, dot composition, colon annotations and named constructor fields.
- Public contracts are explicit; local inference is preferred. No implicit
  coercion, hidden I/O, name-based dependency injection or exception machinery.
- HTTP, UI, jobs and databases are libraries, not grammar extensions.
- No macros or arbitrary compile-time execution as a shortcut to expressiveness.
  Any static evaluation is deterministic, bounded, inspectable and effect-free.
- Prefer nominal records and sums, ordinary functions and composition.
- Existing parenthesized records and -> ! unit failure syntax remain canonical
  until a separate ADR changes them. Multiline records, general named calls,
  stored functions, generics and qualified types need independent specifications.
- The formatter, diagnostics, examples and machine-readable contracts must agree.
  Agent token savings are measured on successful tasks, not character counts.

## Admission

Every syntax change needs a grammar delta, precise semantics and evaluation
order, alternatives using existing constructs, security and resource effects,
compatibility and migration, positive and negative tests, and a formatter test.
Use proposed, specified, implemented, validated and stable as distinct states.
Do not silently stabilize experimental examples. A failed validation blocks
graduation, not further explicitly provisional development.

See docs/helix-lessons.md: avoid divergent name resolution, fail-open defaults,
single-file-only tests and claims unsupported by executable evidence.
