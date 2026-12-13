# Fastc changelog

## Unreleased — managed-frames development

Initial consolidated record; not an exhaustive historical changelog.

- Core language, records, sum types, optionals, typed errors, tuples, sized integers, lambdas, strings and maps documented in README.
- Semantic optimization and managed-frame research continue; production certification is separate.
- Added float round/floor/ceil/trunc and effect classification (37a5aec, c2a54b4).
- Specialized single native integer print (29bebe2). Rounding executable stripped size measured 22736 -> 14544 bytes; C 14472. CPU/RSS follow-up pending.
- Recorded resource scorecard and baseline golden failure (8b312d2).
- Updated obsolete record diagnostics and added positive positional/named constructor fixture (06deb30, 0380490); focused validation pending.
- Established provisional language contract, capability inventory and engineering assurance policy. Historical/API audit and full certification pending.

- Experimental declarative views (docs/ui-grammar.md): the `view`/`state`/`derive` grammar with an executable ambiguity corpus; a typed UI IR checked against the versioned web schema `fastc-html-1`; lowering to std.html's balanced builder for native SSR; compiler-generated transactional browser code for client views; `fastc ui facts|client|classes|assets`; the native UI lab migrated to views, with pinned Tailwind 4.3.5.

For detailed decisions see docs/adr/, docs/semantic-optimization-ledger.md and research/RESOURCE-SCORECARD.md.
