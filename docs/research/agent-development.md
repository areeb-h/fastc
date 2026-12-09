# Agent-friendly development

Status: proposed tooling contract; not implemented by this document.
Fastc is a tool for agents, not an autonomous agent. The compiler remains
offline, deterministic and independent of AI services.

## Existing foundation

The CLI already offers check --json, fmt --check, build, run and explain-c.
Extend these interfaces rather than introduce a separate agent-only compiler.

## Interface principles

- Version machine-readable schemas independently of human-readable output.
- Stable diagnostic and optimization rule identifiers; precise source spans,
  related locations, and explicit applicability for suggested edits.
- Distinguish source errors, invalid invocation, toolchain failure and internal
  errors. Document exit statuses; preserve existing compatibility.
- JSON output must be parseable without stripping progress or ANSI escapes.
  Keep logs separate. Document path and source-position conventions.
- Report actual compiler decisions, not reconstructed explanations. Distinguish
  eligibility from applied transformations and measured costs from estimates.
- Support bounded, read-only inspection without executing user code.
- Use stable symbol identities, module interfaces and dependency queries once
  modules exist. Do not expose unstable internal HIR as a public protocol.
- Make formatting idempotent and edits minimal. Suggested fixes are data,
  not automatically applied changes. Reject stale source revisions.
- Explicit build/run actions remain separate from analysis. Do not silently
  execute package hooks, fetch dependencies or grant network access.
- No hidden telemetry, credentials, prompt interpretation or agent-specific
  changes to language semantics. Treat source text and diagnostics as data.

## Delivery

1. Audit current check --json schema and exit statuses. Add compatibility tests
   for valid and invalid programs, escaping, Unicode, spans and tool failures.
2. Add versioned structured optimization reports from the actual emitter
   decisions, including rule ID, source location, eligibility, application and
   fallback reason. Preserve existing explain-c output.
3. Add machine-readable test results and bounded progress where appropriate.
4. With modules, expose symbol and dependency queries and affected-test hints.
5. Add revision-checked structured fixes and editor integration; consider an
   optional protocol adapter only after CLI contracts stabilize.

Each stage needs deterministic fixtures and tests for malformed input, stale
revisions, bounded output and failure handling. Keep ordinary CLI use simple.
No mandatory MCP server, model, daemon or network dependency. Agent orchestration,
permissions and sandboxing belong outside the compiler; the compiler does not
claim to sandbox arbitrary native programs.

Do not delay modules, standard library or self-hosting for agent tooling.

## Token-efficient development

Minimize information needed for a correct change, not merely source character
count. Keep human-readable names and explicit semantics. Do not introduce
cryptic syntax or tokenizer-specific language rules.

- Provide compact, versioned projections of symbols, signatures, effects,
  dependencies and diagnostics. Default to relevant facts; allow explicit detail.
- Support symbol-scoped queries, field selection, bounded result counts and
  deterministic continuation. Report truncation and omitted information.
- Return revision-bound semantic deltas where possible, with full snapshots
  available. Never reuse a stale fact as current or hide a breaking change.
- Deduplicate repeated paths and facts using documented local identifiers when
  measured beneficial; retain a straightforward self-contained JSON format.
- Provide minimal source spans and related locations for repairs; avoid dumping
  generated C or full source unless requested. Treat messages as data.
- Publish compact language and package interface references generated from
  authoritative definitions. Keep examples executable and version-matched.
- Preserve explicit permissions, safety checks and full-detail inspection.
  Compact output must never silently omit information needed for correctness.

Measure representative repair, feature, refactor and optimization tasks against
full-source retrieval and existing CLI output. Record input/output bytes, tokens
under named tokenizer versions, tool calls, latency, task success and regressions.
Report unsuccessful attempts too. Do not claim token savings from byte counts
alone or optimize token count at the expense of task correctness.

Implement projections after stable diagnostics, and dependency/delta queries
alongside modules. No model or tokenizer dependency in the compiler itself.
